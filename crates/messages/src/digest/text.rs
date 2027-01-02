use super::*;

#[must_use]
pub fn entry_text(entry: &DigestEntry) -> String {
    let line = |text: &str| text.replace(['\n', '\r'], " ");
    let link = entry
        .link
        .as_ref()
        .map_or_else(String::new, |link| format!(" ({link})"));
    let mut text = format!(
        "{} is {}{link}{}\n  last: {}\n  open todos: {}",
        line(&entry.name),
        kind_word(entry.kind),
        answers_text(&entry.earlier),
        line(&entry.last),
        entry.todos
    );
    if !entry.pads.is_empty() {
        text.push_str("\n  pads: ");
        text.push_str(&line(&entry.pads.join(", ")));
    }
    text
}

pub(crate) fn answers_text(answers: &[String]) -> String {
    answers
        .iter()
        .map(|answer| format!("\n  answer: {}", answer.replace(['\n', '\r'], " ")))
        .collect()
}

pub(crate) fn kind_word(kind: Kind) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

#[must_use]
pub fn push_body(entry: &DigestEntry) -> String {
    format!("[digest] {}", entry_text(entry))
}

pub(crate) fn cut(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_owned();
    }
    let mut end = max.saturating_sub(CUT.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}{CUT}", &text[..end])
}

pub(super) fn first_line(text: &str) -> String {
    cut(text.lines().next().unwrap_or_default(), LAST_BYTES)
}

pub(crate) fn rolled(entry: &DigestEntry) -> DigestEntry {
    let mut entry = entry.clone();
    entry.last = first_line(&entry.last);
    fit(entry, ENTRY_BYTES)
}

pub(crate) fn answers(entry: &DigestEntry) -> Vec<String> {
    let last = entry.answered.then(|| first_line(&entry.last));
    entry.earlier.iter().cloned().chain(last).collect()
}

pub(crate) fn told_lines(entry: &DigestEntry) -> impl Iterator<Item = String> + '_ {
    let last = first_line(&entry.last);
    entry.earlier.iter().cloned().chain([last])
}

pub(crate) fn replacing(mut newest: DigestEntry, older: Option<&DigestEntry>) -> DigestEntry {
    let mut earlier = older.map_or_else(Vec::new, answers);
    let last = first_line(&newest.last);
    newest.answered |= earlier.contains(&last);
    earlier.append(&mut newest.earlier);
    let mut said = std::collections::HashSet::new();
    earlier.retain(|answer| *answer != last && said.insert(answer.clone()));
    newest.earlier = earlier;
    newest
}

fn size(entry: &DigestEntry) -> usize {
    let json = serde_json::to_string(entry).map_or(usize::MAX, |json| json.len());
    json.max(entry_text(entry).len())
}

pub(crate) fn fit(mut entry: DigestEntry, max: usize) -> DigestEntry {
    let earlier = std::mem::take(&mut entry.earlier);
    let answered = std::mem::take(&mut entry.answered);
    let entry = fit_newest(entry, max);
    DigestEntry {
        earlier,
        answered,
        ..entry
    }
}

fn fit_newest(mut entry: DigestEntry, max: usize) -> DigestEntry {
    while size(&entry) > max && entry.last.len() > CUT.len() {
        let over = size(&entry) - max;
        let max = entry.last.len().saturating_sub(over).max(CUT.len());
        entry.last = cut(&entry.last, max);
    }
    while size(&entry) > max && entry.pads.len() > 1 {
        entry.pads.pop();
        if let Some(end) = entry.pads.last_mut() {
            *end = CUT.to_owned();
        }
    }
    while size(&entry) > max && entry.name.len() > CUT.len() {
        let over = size(&entry) - max;
        let max = entry.name.len().saturating_sub(over).max(CUT.len());
        entry.name = cut(&entry.name, max);
    }
    entry
}
