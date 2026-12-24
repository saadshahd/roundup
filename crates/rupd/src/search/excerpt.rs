use contracts::search::Span;
use unicode_normalization::char::{decompose_canonical, is_combining_mark};

const LEAD: usize = 28;
const WIDTH: usize = 160;
const TOGETHER: usize = 90;
const MOST_PLACES: usize = 200;
const MOST_WORDS: usize = 12;

pub(super) fn folded(c: char) -> char {
    if c.is_ascii() {
        return c.to_ascii_lowercase();
    }
    let mut base = None;
    decompose_canonical(c, |part| {
        if !is_combining_mark(part) {
            base.get_or_insert(part);
        }
    });
    base.unwrap_or(c).to_lowercase().next().unwrap_or(c)
}

pub(super) fn unspaced(c: char) -> bool {
    matches!(c, '\u{e00}'..='\u{e7f}' | '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}')
}

pub(super) fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric() && !is_combining_mark(c))
        .map(|word| {
            word.chars()
                .filter(|&c| !is_combining_mark(c))
                .map(folded)
                .collect::<String>()
        })
        .filter(|word| !word.is_empty())
        .take(MOST_WORDS)
        .collect()
}

pub(super) fn starts_a_word(text: &str, word: &str) -> bool {
    text.split(|c: char| !c.is_alphanumeric()).any(|known| {
        known
            .chars()
            .map(folded)
            .take(word.chars().count())
            .eq(word.chars())
    })
}

fn plain(text: &str) -> Vec<char> {
    let mut plain: Vec<char> = Vec::with_capacity(text.len());
    let mut link: Option<usize> = None;
    let mut skipping = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            _ if skipping => skipping = c != ')' && !c.is_whitespace(),
            '*' | '`' | '>' | '|' => {}
            '[' => {
                link = Some(plain.len());
                plain.push(c);
            }
            ']' if chars.peek() == Some(&'(') && link.is_some() => {
                if let Some(at) = link.take() {
                    plain.remove(at);
                }
                skipping = true;
            }
            c if c.is_whitespace() => {
                if plain.last().is_some_and(|&last| last != ' ') {
                    plain.push(' ');
                }
            }
            c => plain.push(c),
        }
    }
    plain
}

pub(super) struct Excerpt {
    pub(super) text: String,
    pub(super) ranges: Vec<Span>,
    pub(super) together: bool,
}

pub(super) fn excerpt(text: &str, words: &[String], name: &str) -> Excerpt {
    let chars = plain(text);
    let words: Vec<(Vec<char>, bool)> = words
        .iter()
        .map(|word| (word.chars().collect(), !starts_a_word(name, word)))
        .collect();
    let all_named = words.iter().all(|&(_, wanted)| !wanted);
    let mut places: Vec<Vec<usize>> = vec![Vec::new(); words.len()];
    let mut found: Vec<(usize, usize)> = Vec::new();
    let mut inside = false;
    for (at, &c) in chars.iter().enumerate() {
        let starts = !inside;
        inside = c.is_alphanumeric();
        if !inside || !starts {
            continue;
        }
        for ((word, _), places) in words.iter().zip(&mut places) {
            let matched = chars
                .get(at..at + word.len())
                .is_some_and(|part| part.iter().zip(word).all(|(&c, &w)| folded(c) == w));
            if matched {
                found.push((at, at + word.len()));
                if places.len() < MOST_PLACES {
                    places.push(at);
                }
            }
        }
    }
    let wanted: Vec<&Vec<usize>> = words
        .iter()
        .zip(&places)
        .filter(|((_, wanted), _)| *wanted || all_named)
        .map(|(_, places)| places)
        .collect();
    let closest = wanted
        .iter()
        .flat_map(|places| places.iter())
        .filter_map(|&start| {
            let last = wanted
                .iter()
                .map(|places| {
                    places
                        .get(places.partition_point(|&at| at < start))
                        .copied()
                })
                .collect::<Option<Vec<_>>>()?;
            Some((last.into_iter().max()? - start, start))
        })
        .min();
    let first = closest.map_or(0, |(_, start)| start);
    let from = if first > LEAD {
        (first - LEAD..first)
            .find(|&at| chars.get(at) == Some(&' '))
            .map_or(first, |space| space + 1)
    } else {
        0
    };
    let to = (from + WIDTH).min(chars.len());
    let shown = chars.get(from..to).unwrap_or_default();
    let lead = u32::from(from > 0);
    let units = |upto: usize| -> u32 {
        lead + shown
            .iter()
            .take(upto - from)
            .map(|c| c.len_utf16() as u32)
            .sum::<u32>()
    };
    let mut ranges: Vec<Span> = Vec::new();
    let mut done = 0;
    for (start, end) in found {
        if start >= from.max(done) && start < to {
            done = end.min(to);
            ranges.push(Span {
                start: units(start),
                end: units(done),
            });
        }
    }
    Excerpt {
        text: std::iter::repeat_n('…', lead as usize)
            .chain(shown.iter().copied())
            .collect(),
        ranges,
        together: closest.is_some_and(|(wide, _)| wide <= TOGETHER),
    }
}
