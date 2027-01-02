use std::collections::HashSet;
use std::hash::Hasher;

use fnv::FnvHasher;
use unicode_segmentation::UnicodeSegmentation;

use super::{
    Verdict, asks, denies, flat_straight, has, holds_ask, is_courtesy, is_list_item, is_offer,
    is_quoted, model_input, sentence, sentences, without_inline_code, without_urls,
};

const READ: usize = 24;

const LETTERS: usize = 400;

const BUCKETS: usize = 1 << 17;

static WEIGHTS: &[u8; BUCKETS * 2] = include_bytes!("weights.bin");

const UNIT: f32 = 1024.0;

const ASKS_FROM: f32 = 0.92;

const REPORTS_TO: f32 = 0.2;

const CLOSERS: [char; 11] = ['"', '\'', ')', ']', '*', '_', '>', '”', '’', '）', '」'];

const QUESTION: [char; 2] = ['?', '？'];

pub(crate) struct Sentence {
    pub(crate) text: String,
    marks: Vec<&'static str>,
    around: Vec<String>,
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
    if ends_with_question(text) && !is_quoted(text) && !text.trim_end().ends_with(['）', ')']) {
        Some("asks")
    } else if text.contains(QUESTION) {
        Some("holds ?")
    } else if text.trim_end_matches(CLOSERS).ends_with([':', '：']) {
        Some(if opens_a_question(text) {
            "asks"
        } else {
            "opens"
        })
    } else {
        None
    }
}

const WHY: [&str; 7] = [
    "why",
    "warum",
    "pourquoi",
    "почему",
    "为什么",
    "為什麼",
    "なぜ",
];

const PAST: [&str; 7] = [
    "caused", "changed", "happened", "failed", "broke", "went", "was",
];

const ANSWERS: [&str; 7] = ["yes", "yep", "no", "nope", "not", "none", "because"];

const NUMBERS: [&str; 13] = [
    "0", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "once",
    "twice",
];

fn is_answered(question: &Sentence, next: &Sentence) -> bool {
    let asked = question.text.to_lowercase();
    if !question.marks.contains(&"asks")
        || next.marks.contains(&"asks")
        || asked
            .unicode_words()
            .any(|word| ["you", "your"].contains(&word))
    {
        return false;
    }
    let mut opening = asked
        .unicode_words()
        .skip_while(|word| ["so", "and", "but"].contains(word));
    let first = opening.next().unwrap_or("");
    let why = WHY
        .iter()
        .any(|why| first == *why || asked.starts_with(why));
    let past = first == "what" && opening.next().is_some_and(|word| PAST.contains(&word));
    let answer = words(&next.text);
    let answer = answer.first().map_or("", String::as_str);
    let directly = next.paragraph == question.paragraph && !question.marks.contains(&"then code");
    let counted = first == "how" && directly && NUMBERS.contains(&answer);
    why || past || counted || ANSWERS.contains(&answer)
}

fn opens_a_question(text: &str) -> bool {
    let first = text.unicode_words().next().unwrap_or("").to_lowercase();
    ["would", "should", "shall", "do", "can", "could"].contains(&first.as_str())
        || holds_ask(text)
        || is_offer(text)
}

fn question_in_last_block(text: &str) -> Option<&str> {
    let (body, _) = text
        .trim_end()
        .rsplit_once('\n')
        .filter(|(_, last)| last.trim() == "```")?;
    let line = body.trim_end().lines().last()?;
    ends_with_question(line).then_some(line)
}

pub(crate) fn last_sentences(text: &str) -> Vec<Sentence> {
    let mut found: Vec<Sentence> = Vec::new();
    let (mut fenced, mut gap, mut paragraph) = (false, false, 0);
    let text = model_input(text);
    let asked = question_in_last_block(text);
    for line in text.lines() {
        let in_code = asked.is_some_and(|asked| std::ptr::eq(asked, line));
        let line = line.trim();
        let fence = line.starts_with("```");
        if fence {
            fenced = !fenced;
        }
        if fence || (fenced && !in_code) {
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
        let line = without_inline_code(line);
        let line = without_urls(&line);
        let parts: Vec<&str> = sentences(&line)
            .filter(|part| !denies(part) && !is_courtesy(part))
            .collect();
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
                around: Vec::new(),
                paragraph,
                paragraphs_after: 0,
                sentences_after: 0,
            });
        }
    }
    let answered: Vec<bool> = found
        .windows(2)
        .map(|pair| matches!(pair, [question, next] if is_answered(question, next)))
        .collect();
    let mut answered = answered.into_iter();
    found.retain(|_| !answered.next().unwrap_or(false));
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
    let around = surroundings(&kept);
    for (sentence, around) in kept.iter_mut().zip(around) {
        sentence.around = around;
    }
    kept
}

fn surroundings(read: &[Sentence]) -> Vec<Vec<String>> {
    let mut said = HashSet::new();
    let mut found = Vec::with_capacity(read.len());
    for (at, sentence) in read.iter().enumerate() {
        let kind = match (sentence.marks.contains(&"asks"), is_offer(&sentence.text)) {
            (true, true) => "offered",
            (true, false) => "asked",
            (false, true) => "offer",
            (false, false) => "said",
        };
        let words = words(&sentence.text);
        let long = words.iter().filter(|word| word.chars().count() > 3);
        let again = long.clone().filter(|word| said.contains(*word)).count();
        let share = again * 4 / long.count().max(1);
        let before = at.checked_sub(1).and_then(|at| read.get(at));
        let mut around = vec![
            format!("{kind} at {}", at / 3),
            format!("{kind} said again {share}"),
        ];
        for (place, sentence) in [
            ("is", Some(sentence)),
            ("after", before),
            ("before", read.get(at + 1)),
        ] {
            let marks = sentence.map_or(&[][..], |sentence| &sentence.marks);
            around.extend(marks.iter().map(|mark| format!("{kind} {place} {mark}")));
        }
        found.push(around);
        said.extend(words);
    }
    found
}

const PUTS: [&str; 9] = [
    "should",
    "shall",
    "do you want",
    "do you prefer",
    "do you think",
    "would you",
    "can you",
    "could you",
    "want me to",
];

const DEPENDS: [&str; 7] = [
    "if you",
    "if you'd",
    "when you",
    "once you",
    "in case you",
    "example",
    "e g",
];

const STEPS: [&str; 14] = [
    "commit",
    "push",
    "merge",
    "pr",
    "deploy",
    "release",
    "publish",
    "submit",
    "implement",
    "implementing",
    "start",
    "proceed",
    "review",
    "feedback",
];

const WHEN_TOLD: [&str; 3] = [" when you", " whenever ", " once you"];

const BEFORE: [&str; 4] = [
    " before i ",
    " before we ",
    " before starting ",
    " before proceeding ",
];

const NEEDED: [&str; 9] = [
    " please ",
    " let me know ",
    " tell me ",
    " decide ",
    " decision ",
    " decisions ",
    " question ",
    " questions ",
    " clarify ",
];

const THEN: [&str; 4] = [" then i'll ", " and i'll ", " then i can ", " so i can "];

const LEAVE: [&str; 12] = [
    " you agree ",
    " you approve ",
    " you've approved ",
    " you confirm ",
    " you've confirmed ",
    " you're ok ",
    " you're okay ",
    " you're happy ",
    " that works ",
    " this looks good ",
    " that looks good ",
    " they are correct ",
];

const WIDE_LEAVE: [&str; 6] = ["认可", "認可", "同意", "批准", "没问题", "沒問題"];

const WIDE_TELLS: [&str; 6] = [
    "请告诉我",
    "请先告诉我",
    "請告訴我",
    "請先告訴我",
    "请回答",
    "请先回答",
];

fn holds(text: &str, phrases: &[&str]) -> bool {
    phrases.iter().any(|phrase| text.contains(phrase))
}

fn waits_ready(flat: &str) -> bool {
    [" ready to ", " ready for "].iter().any(|ready| {
        flat.split_once(ready).is_some_and(|(_, rest)| {
            let step = rest.split(' ').take(3).any(|word| STEPS.contains(&word));
            step && !rest.starts_with("you ") && (holds(rest, &WHEN_TOLD) || holds(rest, &BEFORE))
        })
    })
}

fn waits_before(flat: &str) -> bool {
    let please = flat
        .split_once(" please ")
        .is_some_and(|(_, rest)| holds(rest, &THEN) && !rest.starts_with("feel free "));
    please || (holds(flat, &[" before i ", " before we "]) && holds(flat, &NEEDED))
}

fn waits_for_leave(flat: &str) -> bool {
    let goes_on = holds(flat, &[" i'll ", " i will "]);
    let leave = [" if ", " once ", " as soon as "]
        .iter()
        .filter_map(|when| flat.split_once(when))
        .any(|(_, rest)| {
            LEAVE
                .iter()
                .any(|leave| rest.starts_with(leave.trim_start()))
        });
    let answers = [" answer ", " confirm "]
        .iter()
        .any(|word| flat.starts_with(word));
    goes_on && leave || answers && (goes_on || flat.contains(" i "))
}

fn waits_wide(text: &str) -> bool {
    let leave = text
        .split_once(['你', '您'])
        .and_then(|(_, rest)| WIDE_LEAVE.iter().find_map(|word| rest.split_once(word)))
        .is_some_and(|(_, rest)| rest.contains('我'));
    leave || (holds(text, &WIDE_TELLS) && !text.contains(['如', '若']))
}

const PARAGRAPHS_BELOW: usize = 4;

pub(super) fn put_question(read: &[Sentence]) -> Option<String> {
    read.iter()
        .rev()
        .take_while(|sentence| sentence.paragraphs_after <= PARAGRAPHS_BELOW)
        .find(|sentence| sentence.is_put() || sentence.waits())
        .map(|sentence| super::sentence(&sentence.text))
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

fn hashed_letters(run: &[char]) -> u64 {
    let mut hasher = FnvHasher::default();
    hasher.write(b"letters ");
    for letter in run {
        hasher.write(letter.encode_utf8(&mut [0; 4]).as_bytes());
    }
    hasher.finish()
}

impl Sentence {
    fn is_put(&self) -> bool {
        let marked = |mark: &str| self.marks.contains(&mark);
        if !marked("asks") || ["heading", "table", "quote"].into_iter().any(marked) {
            return false;
        }
        let choices_follow = marked("then list") || marked("then code");
        let flat = flat_straight(&self.text);
        let starts = |word: &str| flat.starts_with(&format!(" {word} "));
        (choices_follow || (self.text.contains(QUESTION) && !is_offer(&self.text)))
            && (has(&flat, &PUTS) || starts("which") || starts("want to"))
            && !has(&flat, &DEPENDS)
    }

    fn waits(&self) -> bool {
        let marked = |mark: &str| self.marks.contains(&mark);
        if ["heading", "table", "quote"].into_iter().any(marked) || is_quoted(&self.text) {
            return false;
        }
        let flat = flat_straight(&self.text);
        let whole = flat.split(' ').count() > 4 || !self.text.is_ascii();
        let quotes = self.text.contains(['」', '”', '“', '「']);
        (marked("asks") && marked("asked before") && whole && !quotes && !is_offer(&self.text))
            || waits_ready(&flat)
            || waits_before(&flat)
            || waits_for_leave(&flat)
            || waits_wide(&self.text)
    }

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
        found.extend(self.around.iter().map(|around| hashed(around)));
        for size in 1..=3 {
            found.extend(words.windows(size).map(|run| hashed_run("words", run)));
        }
        for size in 1..=2 {
            found.extend(words.get(..size).map(|run| hashed_run("first", run)));
        }
        let last = words.len().saturating_sub(1);
        found.extend(words.get(last..).map(|run| hashed_run("last", run)));
        let spaced = words.iter().rev().flat_map(|word| [word, " "]);
        let spelled = spaced.flat_map(|part| part.chars().rev());
        let mut letters: Vec<char> = std::iter::once('$').chain(spelled).take(LETTERS).collect();
        if let Some(first) = letters.last_mut().filter(|first| **first == ' ') {
            *first = '^';
        }
        letters.reverse();
        found.reserve_exact(3 * letters.len());
        for size in 3..=5 {
            found.extend(letters.windows(size).map(hashed_letters));
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    pub(crate) fn buckets(&self) -> impl Iterator<Item = (usize, bool)> {
        self.features().into_iter().map(|hash| {
            let bucket = usize::try_from(hash >> 1).unwrap_or(0) % (BUCKETS - 1) + 1;
            (bucket, hash & 1 == 0)
        })
    }

    pub(crate) fn odds(&self) -> f32 {
        self.buckets()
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

fn log_odds(likely: f32) -> f32 {
    (likely / (1.0 - likely)).ln()
}

fn weight(bucket: usize) -> f32 {
    let (weights, _) = WEIGHTS.as_chunks::<2>();
    weights
        .get(bucket)
        .map_or(0.0, |bytes| f32::from(i16::from_le_bytes(*bytes)) / UNIT)
}

pub(super) fn verdict(read: &[Sentence]) -> Verdict {
    let read: Vec<(&Sentence, f32)> = read
        .iter()
        .map(|sentence| {
            let odds = sentence.odds();
            (sentence, odds)
        })
        .collect();
    let asking = read
        .iter()
        .filter(|(_, odds)| *odds >= log_odds(ASKS_FROM))
        .max_by(|(_, one), (_, other)| one.total_cmp(other));
    if let Some((likeliest, _)) = asking {
        asks(sentence(&likeliest.text))
    } else if read.iter().all(|(_, odds)| *odds <= log_odds(REPORTS_TO)) {
        Verdict::Reports
    } else {
        Verdict::Unclear
    }
}
