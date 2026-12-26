use std::hash::Hasher;

use fnv::FnvHasher;
use unicode_segmentation::UnicodeSegmentation;

use super::{
    Verdict, asks, denies, is_list_item, model_input, sentence, sentences, without_inline_code,
    without_urls,
};

const READ: usize = 24;

const BUCKETS: usize = 1 << 13;

static WEIGHTS: &[u8; BUCKETS * 2] = include_bytes!("weights.bin");

const UNIT: f32 = 1024.0;

const SURE: f32 = 0.8;

const CLOSERS: [char; 11] = ['"', '\'', ')', ']', '*', '_', '>', '”', '’', '）', '」'];

const QUESTION: [char; 2] = ['?', '？'];

pub(crate) struct Sentence {
    pub(crate) text: String,
    marks: Vec<&'static str>,
    paragraph: usize,
    paragraphs_after: usize,
    sentences_after: usize,
}

pub(super) fn ends_with_question(text: &str) -> bool {
    text.trim_end_matches(|mark: char| {
        !mark.is_alphanumeric() && !".!:`。！：".contains(mark) && !QUESTION.contains(&mark)
    })
    .ends_with(QUESTION)
}

fn line_marks(line: &str) -> Vec<&'static str> {
    let mut marks = Vec::new();
    if is_list_item(line) {
        marks.push("list");
    }
    for (start, mark) in [('#', "heading"), ('|', "table"), ('>', "quote")] {
        if line.starts_with(start) {
            marks.push(mark);
        }
    }
    marks
}

fn sentence_marks(text: &str) -> Option<&'static str> {
    if ends_with_question(text) && !text.trim_end().ends_with(['）', ')']) {
        Some("asks")
    } else if text.contains(QUESTION) {
        Some("holds ?")
    } else if text.trim_end_matches(CLOSERS).ends_with([':', '：']) {
        Some("opens")
    } else {
        None
    }
}

pub(crate) fn last_sentences(text: &str) -> Vec<Sentence> {
    let mut found: Vec<Sentence> = Vec::new();
    let (mut fenced, mut gap, mut paragraph) = (false, false, 0);
    for line in model_input(text).lines().map(str::trim) {
        let fence = line.starts_with("```");
        if fence {
            fenced = !fenced;
        }
        if fence || fenced {
            if let Some(before) = found.last_mut()
                && !before.marks.contains(&"then code")
            {
                before.marks.push("then code");
            }
            continue;
        }
        if !line.contains(char::is_alphanumeric) {
            gap = true;
            continue;
        }
        paragraph += usize::from(std::mem::take(&mut gap));
        let marks = line_marks(line);
        if marks.contains(&"list")
            && let Some(before) = found.last_mut()
            && !before.marks.contains(&"list")
        {
            before.marks.push("then list");
        }
        let line = without_urls(&without_inline_code(line));
        let parts: Vec<&str> = sentences(&line).filter(|part| !denies(part)).collect();
        let last = parts.len().saturating_sub(1);
        for (at, part) in parts.into_iter().enumerate() {
            let mut marks = marks.clone();
            marks.extend(sentence_marks(part));
            if at > 0 {
                marks.push("mid line");
            }
            if at < last {
                marks.push("line goes on");
            }
            found.push(Sentence {
                text: part.trim().to_owned(),
                marks,
                paragraph,
                paragraphs_after: 0,
                sentences_after: 0,
            });
        }
    }
    let mut kept = found.split_off(found.len().saturating_sub(READ));
    let mut asked_later = false;
    let mut asks_next = false;
    for (after, sentence) in kept.iter_mut().rev().enumerate() {
        sentence.sentences_after = after;
        sentence.paragraphs_after = paragraph - sentence.paragraph;
        let asks = sentence.marks.contains(&"asks");
        if asked_later {
            sentence.marks.push("asked later");
        }
        if asks_next {
            sentence.marks.push("asks next");
        }
        asked_later |= asks;
        asks_next = asks;
    }
    let mut asked_before = false;
    for sentence in &mut kept {
        let asks = sentence.marks.contains(&"asks");
        if asked_before {
            sentence.marks.push("asked before");
        }
        asked_before = asks;
    }
    kept
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .unicode_words()
        .map(|word| {
            if word.contains(|mark: char| !mark.is_ascii_digit()) {
                word.replace('’', "'")
            } else {
                "0".to_owned()
            }
        })
        .collect()
}

fn hashed(feature: &str) -> u64 {
    let mut hasher = FnvHasher::default();
    hasher.write(feature.as_bytes());
    hasher.finish()
}

fn hashed_run(kind: &str, run: &[String]) -> u64 {
    let mut hasher = FnvHasher::default();
    hasher.write(kind.as_bytes());
    for word in run {
        hasher.write(b" ");
        hasher.write(word.as_bytes());
    }
    hasher.finish()
}

impl Sentence {
    fn features(&self) -> Vec<u64> {
        let words = words(&self.text);
        let asks = self.marks.contains(&"asks");
        let last_paragraph = self.paragraphs_after == 0;
        let mut found = vec![
            hashed(&format!(
                "paragraphs {} {asks}",
                self.paragraphs_after.min(5)
            )),
            hashed(&format!("sentences {} {asks}", self.sentences_after.min(4))),
            hashed(&format!("length {}", (words.len() + 1).ilog2())),
        ];
        for mark in &self.marks {
            found.push(hashed(&format!("mark {mark}")));
            found.push(hashed(&format!("mark {mark} {asks} {last_paragraph}")));
        }
        for size in 1..=3 {
            found.extend(words.windows(size).map(|run| hashed_run("words", run)));
        }
        for size in 1..=2 {
            found.extend(words.get(..size).map(|run| hashed_run("first", run)));
        }
        let last = words.len().saturating_sub(1);
        found.extend(words.get(last..).map(|run| hashed_run("last", run)));
        found.sort_unstable();
        found.dedup();
        found
    }

    pub(crate) fn buckets(&self) -> Vec<(usize, bool)> {
        self.features()
            .into_iter()
            .map(|hash| {
                let bucket = usize::try_from(hash >> 1).unwrap_or(0) % (BUCKETS - 1) + 1;
                (bucket, hash & 1 == 0)
            })
            .collect()
    }

    fn odds(&self) -> f32 {
        self.buckets()
            .into_iter()
            .map(|(bucket, adds)| {
                if adds {
                    weight(bucket)
                } else {
                    -weight(bucket)
                }
            })
            .sum::<f32>()
            + weight(0)
    }
}

fn weight(bucket: usize) -> f32 {
    let (weights, _) = WEIGHTS.as_chunks::<2>();
    weights
        .get(bucket)
        .map_or(0.0, |bytes| f32::from(i16::from_le_bytes(*bytes)) / UNIT)
}

pub(super) fn verdict(text: &str) -> Verdict {
    let Some((odds, likeliest)) = last_sentences(text)
        .into_iter()
        .map(|sentence| (sentence.odds(), sentence.text))
        .max_by(|(one, _), (other, _)| one.total_cmp(other))
    else {
        return Verdict::Reports;
    };
    let sure = (SURE / (1.0 - SURE)).ln();
    if odds >= sure {
        asks(sentence(&likeliest))
    } else if odds <= -sure {
        Verdict::Reports
    } else {
        Verdict::Unclear
    }
}
