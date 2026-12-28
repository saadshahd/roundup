const PICK_PHRASES: [&str; 5] = [
    "choose one of",
    "pick one of",
    "which of",
    "let me know which",
    "tell me which",
];

pub(super) fn pick_line(tail: &str) -> Option<&str> {
    let line = tail.lines().rev().find(|line| !line.trim().is_empty())?;
    let lower = line.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && c != ',')
        .collect();
    let letters = words.windows(2).any(|pair| {
        matches!(pair, [first, second] if *first == "pick" && second.len() == 2
            && second.ends_with(',') && second.starts_with(|c: char| c.is_ascii_alphabetic()))
    });
    (letters || PICK_PHRASES.iter().any(|phrase| lower.contains(phrase))).then_some(line)
}
