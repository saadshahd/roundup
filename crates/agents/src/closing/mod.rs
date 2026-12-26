const MAX_LABEL: usize = 120;

pub(crate) fn readable(question: &str) -> Option<String> {
    let line = question.split_whitespace().collect::<Vec<_>>().join(" ");
    if !line.chars().any(char::is_alphabetic) {
        return None;
    }
    if serde_json::from_str::<serde_json::Value>(&line).is_ok_and(|json| !json.is_string()) {
        return None;
    }
    Some(cut(&line))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    Asks(String),
    Reports,
    Unclear,
}

const ASKS: [&str; 21] = [
    "should i",
    "shall i",
    "do you want",
    "would you like",
    "want me to",
    "which would you",
    "which do you",
    "your call",
    "waiting for you",
    "waiting on you",
    "blocked on you",
    "need your",
    "need you to",
    "needs you",
    "input needed",
    "awaiting your",
    "please confirm",
    "please choose",
    "please decide",
    "reply with",
    "tell me which",
];

const ADDRESSES: [&str; 16] = [
    "you",
    "your",
    "please",
    "let me know",
    "which",
    "option",
    "options",
    "prefer",
    "whether",
    "confirm",
    "decide",
    "choose",
    "approve",
    "input",
    "blocked",
    "waiting",
];

const DONE: [&str; 13] = [
    "done",
    "complete",
    "completed",
    "finished",
    "merged",
    "pushed",
    "fixed",
    "implemented",
    "passes",
    "passed",
    "green",
    "shipped",
    "landed",
];

pub(crate) fn rules(text: &str) -> Verdict {
    if let Some(question) = card_question(model_input(text)) {
        return Verdict::Asks(question);
    }
    let tail = without_inline_code(&closing(model_input(text)));
    if tail.trim().is_empty() {
        return Verdict::Reports;
    }
    let lower = tail.to_lowercase();
    if POINTS_ELSEWHERE
        .iter()
        .any(|phrase| lower.contains(&format!("in {phrase} terminal")))
    {
        return Verdict::Reports;
    }
    if let Some(line) = question_line(&tail) {
        return asks(sentence(line));
    }
    let flat = format!(" {} ", without_denied(&tail).join(" "));
    let has = |list: &[&str]| {
        list.iter()
            .any(|phrase| flat.contains(&format!(" {phrase} ")))
    };
    if has(&ASKS) {
        return asks(sentence(&tail));
    }
    let addresses_user = ADDRESSES
        .iter()
        .filter(|word| **word != "waiting")
        .any(|word| flat.contains(&format!(" {word} ")));
    if has(&OWN_WORK) && !addresses_user {
        return Verdict::Reports;
    }
    if has(&ADDRESSES) && !has(&DONE) {
        Verdict::Unclear
    } else {
        Verdict::Reports
    }
}

const POINTS_ELSEWHERE: [&str; 4] = ["that", "its", "another", "the child's"];

fn asks(question: String) -> Verdict {
    readable(&question).map_or(Verdict::Reports, Verdict::Asks)
}

const OWN_WORK: [&str; 11] = [
    "check", "checks", "ci", "build", "builds", "shell", "shells", "timer", "run", "job", "jobs",
];

fn card_question(text: &str) -> Option<String> {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    let (last, body) = lines.split_last()?;
    if last.trim() != "```" {
        return None;
    }
    let open = body
        .iter()
        .rposition(|line| line.trim_start().starts_with("```"))?;
    if body.get(open)?.trim() != "```card" {
        return None;
    }
    let card: serde_json::Value = serde_json::from_str(&body.get(open + 1..)?.join("\n")).ok()?;
    card.get("questions")?
        .as_array()?
        .iter()
        .filter_map(serde_json::Value::as_str)
        .find_map(readable)
}

const MAX_INPUT: usize = 4000;

pub(crate) fn model_input(text: &str) -> &str {
    let from = text.len().saturating_sub(MAX_INPUT);
    let from = (from..=text.len())
        .find(|&at| text.is_char_boundary(at))
        .unwrap_or(text.len());
    text.get(from..).unwrap_or(text)
}

fn cut(text: &str) -> String {
    match text.char_indices().nth(MAX_LABEL) {
        Some((at, _)) => format!("{}…", text.get(..at).unwrap_or(text).trim_end()),
        None => text.to_owned(),
    }
}

fn question_line(tail: &str) -> Option<&str> {
    tail.lines()
        .rev()
        .find(|line| !line.trim().is_empty() && !is_list_item(line))
        .filter(|line| {
            line.trim_end()
                .trim_end_matches(['"', '\'', ')', ']', '*', '_', '>'])
                .ends_with('?')
        })
}

pub(crate) fn sentence(text: &str) -> String {
    let upto = text.trim_end();
    let body = upto.strip_suffix(['?', '.', '!']).unwrap_or(upto);
    let from = body.rfind(['.', '!', '?', '\n']).map_or(0, |at| at + 1);
    let text = upto
        .get(from..)
        .unwrap_or(upto)
        .trim_matches(|mark: char| mark.is_whitespace() || "-*#>_\"'".contains(mark));
    cut(text)
}

const NEGATORS: [&str; 6] = ["nothing", "no", "not", "never", "nobody", "none"];

fn without_denied(text: &str) -> Vec<String> {
    let mut kept = Vec::new();
    for sentence in text.split(['.', '!', '\n']) {
        let list = words(sentence);
        let flat = format!(" {} ", list.join(" "));
        let denied = ASKS.iter().any(|phrase| {
            flat.find(&format!(" {phrase} ")).is_some_and(|at| {
                flat[..at]
                    .split(' ')
                    .any(|word| NEGATORS.contains(&word) || word.ends_with("n't"))
            })
        });
        if !denied {
            kept.extend(list);
        }
    }
    kept
}

fn words(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|mark: char| !mark.is_alphanumeric() && mark != '\'')
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(crate) fn closing(text: &str) -> String {
    let mut fenced = false;
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| {
            if line.trim_start().starts_with("```") {
                fenced = !fenced;
                return false;
            }
            !fenced
        })
        .collect();
    let mut paragraphs = lines
        .split(|line| line.trim().is_empty())
        .filter(|paragraph| !paragraph.is_empty())
        .rev();
    let last = paragraphs.next().unwrap_or_default();
    let above = if last.first().is_some_and(|line| is_list_item(line)) {
        paragraphs.next().unwrap_or_default()
    } else {
        &[]
    };
    above
        .iter()
        .chain(last)
        .copied()
        .collect::<Vec<_>>()
        .join("\n")
}

fn is_list_item(line: &str) -> bool {
    let line = line.trim_start();
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    line.starts_with(['-', '*', '•', '('])
        || (digits > 0
            && line
                .get(digits..)
                .is_some_and(|rest| rest.starts_with(['.', ')'])))
}

pub(crate) fn without_inline_code(text: &str) -> String {
    let mut code = false;
    text.chars()
        .filter(|&mark| {
            if mark == '`' {
                code = !code;
                return false;
            }
            !code
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asks(label: &str) -> Verdict {
        Verdict::Asks(label.to_owned())
    }

    #[test]
    fn a7180a_rules_tell_an_ask_from_a_report() {
        for (text, expected) in [
            ("All done. The PR is merged.", Verdict::Reports),
            ("Fixed the lint; `just check` passes.", Verdict::Reports),
            (
                "Updated three files.\n\nShould I publish three pages or five?",
                asks("Should I publish three pages or five?"),
            ),
            (
                "Two ways:\n\nWhich do you prefer?\n\n1. Ship now\n2. Wait",
                asks("Which do you prefer?"),
            ),
            (
                "Merged.\n\nWant me to open the follow-up",
                asks("Want me to open the follow-up"),
            ),
            (
                "I am blocked on you: need your login.",
                asks("I am blocked on you: need your login."),
            ),
            ("See https://x.test/a?b=1 for the build.", Verdict::Reports),
            (
                "Why it failed? The port was taken. Fixed.",
                Verdict::Reports,
            ),
            ("```\nlet a = b ? c : d;\n```\nDone.", Verdict::Reports),
            ("Merged. You can run `just check` now.", Verdict::Reports),
            ("Here is what you asked for.", Verdict::Unclear),
            ("Let me know if anything else breaks.", Verdict::Unclear),
        ] {
            assert_eq!(rules(text), expected, "{text}");
        }
    }

    #[test]
    fn a7180a_a_denied_ask_is_no_ask() {
        for (text, expected) in [
            ("Nothing is waiting on you.", Verdict::Reports),
            ("Nothing needs you right now.", Verdict::Reports),
            ("No input needed from you.", Verdict::Reports),
            ("I don't need you to do anything.", Verdict::Reports),
            ("Not blocked on you.", Verdict::Reports),
            (
                "I'm waiting on you to pick one.",
                asks("I'm waiting on you to pick one."),
            ),
            ("Should I ship it?", asks("Should I ship it?")),
        ] {
            assert_eq!(rules(text), expected, "{text}");
        }
    }

    #[test]
    fn a7180e_a_closing_card_with_questions_is_an_ask() {
        let card = |json: &str| format!("Answer q1 and q2 below.\n\n```card\n{json}\n```\n");
        assert_eq!(
            rules(&card(r#"{"questions":["", "Which format?", "Why?"]}"#)),
            asks("Which format?")
        );
    }

    #[test]
    fn a7180e_a_card_without_questions_is_no_ask() {
        for text in [
            "Done.\n\n```card\n{\"questions\":[]}\n```".to_owned(),
            "Done.\n\n```card\n{\"facts\":[\"a\"]}\n```".to_owned(),
            "Done.\n\n```card\n{not json\n```".to_owned(),
            "```card\n{\"questions\":[\"Which?\"]}\n```\n\nDone, merged.".to_owned(),
        ] {
            assert_eq!(rules(&text), Verdict::Reports, "{text}");
        }
    }

    #[test]
    fn a7180a_a_long_label_is_cut() {
        let Verdict::Asks(label) = rules(&format!("{}?", "word ".repeat(60))) else {
            panic!("a question asks");
        };
        assert!(label.chars().count() <= MAX_LABEL + 1);
        assert!(label.ends_with('…'));
    }

    #[test]
    fn u10290a_a_stop_pointing_to_another_terminal_stays_idle() {
        assert_eq!(
            rules(
                "Approve the Python script that lists git worktrees and branches in that Terminal?"
            ),
            Verdict::Reports
        );
        assert_eq!(
            rules("Should I publish three pages or five?"),
            asks("Should I publish three pages or five?")
        );
    }
}
