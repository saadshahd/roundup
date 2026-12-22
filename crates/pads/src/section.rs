use pulldown_cmark::{Event, Parser, Tag, TagEnd};

struct Heading {
    level: usize,
    title: String,
    line: usize,
}

fn headings(text: &str) -> Vec<Heading> {
    let mut found = Vec::new();
    let mut open: Option<Heading> = None;
    for (event, range) in Parser::new(text).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                let line = text[..range.start].rfind('\n').map_or(0, |i| i + 1);
                let indent = &text[line..range.start];
                let atx = text[range.start..].starts_with('#')
                    && indent.len() <= 3
                    && indent.bytes().all(|b| b == b' ');
                open = atx.then(|| Heading {
                    level: level as usize,
                    title: String::new(),
                    line,
                });
            }
            Event::Text(t) | Event::Code(t) => {
                if let Some(h) = &mut open {
                    h.title.push_str(&t);
                }
            }
            Event::End(TagEnd::Heading(_)) => found.extend(open.take()),
            _ => {}
        }
    }
    found
}

fn normalize(title: &str) -> String {
    caseless::default_case_fold_str(&title.split_whitespace().collect::<Vec<_>>().join(" "))
}

pub fn wanted(heading: &str) -> String {
    normalize(heading.trim_start_matches('#'))
}

pub struct Found {
    pub heading: String,
    pub text: String,
}

fn slice(text: &str, range: std::ops::Range<usize>) -> &str {
    text.get(range).unwrap_or_default()
}

fn end_of(all: &[Heading], at: usize, text: &str) -> usize {
    let level = all.get(at).map_or(0, |h| h.level);
    all.iter()
        .skip(at + 1)
        .find(|h| h.level <= level)
        .map_or(text.len(), |h| h.line)
}

pub fn find(text: &str, wanted: &str) -> Option<Found> {
    let all = headings(text);
    let (at, this) = all
        .iter()
        .enumerate()
        .find(|(_, h)| normalize(&h.title) == wanted)?;
    let end = end_of(&all, at, text);
    let start = slice(text, this.line..end)
        .find('\n')
        .map_or(end, |i| this.line + i + 1);
    Some(Found {
        heading: this.title.clone(),
        text: slice(text, start..end)
            .trim_matches('\n')
            .trim_end()
            .to_owned(),
    })
}

pub fn insert(text: &str, wanted: &str, add: &str) -> Result<String, Vec<String>> {
    let all = headings(text);
    let Some(at) = all.iter().position(|h| normalize(&h.title) == wanted) else {
        return Err(all
            .iter()
            .map(|h| format!("{} {}", "#".repeat(h.level), h.title))
            .collect());
    };
    let end = end_of(&all, at, text);
    let content_end = slice(text, 0..end).trim_end().len();
    let add = add
        .strip_suffix("\r\n")
        .or_else(|| add.strip_suffix('\n'))
        .unwrap_or(add);
    Ok(match slice(text, content_end..end).find('\n') {
        Some(offset) => {
            let at = content_end + offset + 1;
            format!(
                "{}{add}\n{}",
                slice(text, 0..at),
                slice(text, at..text.len())
            )
        }
        None => format!(
            "{}\n{add}{}",
            slice(text, 0..end),
            slice(text, end..text.len())
        ),
    })
}
