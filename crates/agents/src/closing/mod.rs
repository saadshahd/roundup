#[path = "../stop_judge/pick.rs"]
mod pick;
pub(crate) mod weigh;

use std::borrow::Cow;

use unicode_segmentation::UnicodeSegmentation;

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

const ASKS: [&str; 51] = [
    "should i",
    "shall i",
    "do you want",
    "which would you",
    "which do you",
    "would you prefer",
    "do you prefer",
    "your call",
    "waiting for you",
    "waiting for your",
    "waiting on you",
    "waiting on your",
    "blocked on you",
    "need your",
    "need you to",
    "needs you",
    "i need the",
    "i'll need the",
    "input needed",
    "awaiting your",
    "please confirm",
    "please choose",
    "please decide",
    "please paste",
    "please provide",
    "please review",
    "please send",
    "please share",
    "reply with",
    "send me",
    "paste it here",
    "confirm and i",
    "whenever you say",
    "let me know how",
    "let me know what",
    "let me know when",
    "let me know which",
    "can you confirm",
    "can you paste",
    "can you run",
    "can you share",
    "could you confirm",
    "could you paste",
    "could you run",
    "could you share",
    "tell me",
    "say go",
    "paste the output",
    "please run",
    "please restart",
    "let me know once",
];

const WIDE_ASKS: [&str; 11] = [
    "告诉我",
    "请确认",
    "请选择",
    "等待你",
    "等待您",
    "需要你",
    "如果你确认",
    "如果你同意",
    "教えてください",
    "お待ちし",
    "を待っています",
];

const ADDRESSES: [&str; 15] = [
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
];

pub(crate) fn rules(text: &str) -> Verdict {
    plain_rules(text).unwrap_or_else(|| {
        let read = weigh::last_sentences(text);
        put(&read).unwrap_or_else(|| weigh::verdict(&read))
    })
}

pub(crate) fn put(read: &[weigh::Sentence]) -> Option<Verdict> {
    weigh::put_question(read).map(asks)
}

pub(crate) fn plain_rules(text: &str) -> Option<Verdict> {
    if let Some(question) = card_question(model_input(text)) {
        return Some(Verdict::Asks(question));
    }
    let closing = closing(model_input(text));
    let tail = without_inline_code(&closing);
    let lower = tail.to_lowercase();
    if POINTS_ELSEWHERE
        .iter()
        .any(|phrase| lower.contains(&format!("in {phrase} terminal")))
    {
        return Some(Verdict::Reports);
    }
    if let Some(line) = question_line(&tail) {
        return Some(asks(sentence(line)));
    }
    if let Some(line) = pick::pick_line(&tail) {
        return Some(asks(sentence(line)));
    }
    if let Some(stated) = sentences(&tail)
        .filter(|sentence| asks_plainly(sentence))
        .last()
    {
        return Some(asks(sentence(stated)));
    }
    if !lower.contains("waiting") {
        return None;
    }
    let flat = flat(&tail);
    (has(&flat, &["waiting"]) && has(&flat, &OWN_WORK) && !has(&flat, &ADDRESSES))
        .then_some(Verdict::Reports)
}

fn flat(text: &str) -> String {
    flattened(text, |mark| mark)
}

fn flat_straight(text: &str) -> String {
    flattened(text, |mark| if mark == '’' { '\'' } else { mark })
}

fn flattened(text: &str, read: impl Fn(char) -> char) -> String {
    let mut flat = String::with_capacity(text.len() + 2);
    flat.push(' ');
    for mark in text.chars().map(read).flat_map(char::to_lowercase) {
        if mark.is_alphanumeric() || mark == '\'' {
            flat.push(mark);
        } else if !flat.ends_with(' ') {
            flat.push(' ');
        }
    }
    if !flat.ends_with(' ') {
        flat.push(' ');
    }
    flat
}

fn has(flat: &str, phrases: &[&str]) -> bool {
    phrases
        .iter()
        .any(|phrase| flat.contains(&format!(" {phrase} ")))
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
    let (before, kept) = text.split_at(from);
    after_open_fence(before, kept).unwrap_or(kept)
}

fn after_open_fence<'a>(before: &str, kept: &'a str) -> Option<&'a str> {
    let fence = |line: &str| line.trim_start().starts_with("```");
    if before.lines().filter(|line| fence(line)).count() % 2 == 0 {
        return None;
    }
    let mut read = 0;
    for line in kept.split_inclusive('\n') {
        read += line.len();
        if fence(line) {
            return kept.get(read..).filter(|rest| !rest.trim().is_empty());
        }
    }
    None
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
        .filter(|line| weigh::ends_with_question(line) && !is_quoted(line))
        .filter(|line| {
            !sentences(line)
                .last()
                .is_some_and(|last| is_courtesy(last) || is_offer(last))
        })
}

fn is_quoted(line: &str) -> bool {
    line.trim_end_matches(['*', '_', ' ', ')'])
        .ends_with(['"', '”', '」', '’'])
}

const COURTESIES: [&str; 8] = [
    "what's next",
    "what next",
    "what is next",
    "anything else",
    "is there anything else",
    "anything else i can help with",
    "有其他问题吗",
    "还有其他问题吗",
];

pub(crate) fn is_courtesy(sentence: &str) -> bool {
    sentence.len() < 64 && COURTESIES.contains(&flat_straight(sentence).trim())
}

const OFFERED: [&str; 11] = [
    "want me to",
    "want to",
    "want any",
    "need any",
    "would you like",
    "you'd like",
    "anything",
    "is there",
    "say when",
    "say the word",
    "willst du",
];

const NAMES_NO_WORK: [&str; 13] = [
    "next",
    "task",
    "plan",
    "today",
    "work on",
    "working on",
    "discuss",
    "help you",
    "me to",
    "anything",
    "do you need",
    "what's on",
    "what's up",
];

const WIDE_OFFERED: [&str; 8] = [
    "要我",
    "需要我",
    "什么想",
    "什麼想",
    "必要であれば",
    "あれば",
    "他に",
    "どうしますか",
];

const STEPS_NOT_TAKEN: [&str; 31] = [
    "commit",
    "push",
    "merge",
    "proceed",
    "implement",
    "apply",
    "start",
    "go",
    "fix",
    "update",
    "create",
    "set",
    "bump",
    "address",
    "tackle",
    "remove",
    "revert",
    "refactor",
    "rework",
    "rename",
    "replace",
    "rerun",
    "continue",
    "keep",
    "kill",
    "close",
    "deploy",
    "build",
    "rebuild",
    "scaffold",
    "kick off",
];

const DECIDED: [&str; 11] = [
    "proceed", "merge", "start", "go", "keep", "review", "address", "tackle", "clarify", "handle",
    "commit",
];

const WIDE_STEPS_NOT_TAKEN: [&str; 11] = [
    "修", "改", "实现", "實現", "提交", "推送", "部署", "搭", "动手", "動手", "合并",
];

const CHOICES: [&str; 8] = [
    " or should ",
    " or shall ",
    " or do you ",
    " or did you ",
    " or would you ",
    " or are you ",
    " or were you ",
    " or is there ",
];

const LEADS: [&str; 4] = [" so ", " and ", " but ", " now "];

fn is_offer(sentence: &str) -> bool {
    let flat = flat_straight(sentence);
    let asked = LEADS
        .iter()
        .find_map(|lead| flat.strip_prefix(lead))
        .unwrap_or_else(|| flat.trim_start());
    let first = asked.split(' ').next().unwrap_or("");
    match first {
        "what" | "what's" | "who" => return has(&flat, &NAMES_NO_WORK),
        "which" | "how" | "where" | "when" => return false,
        "could" if asked.starts_with("could you ") => return false,
        _ => {}
    }
    let not_taken = steps_after(&flat, &[" want me to ", " like me to "], &STEPS_NOT_TAKEN)
        || steps_after(&flat, &[" want to ", " like to "], &DECIDED);
    let wide = sentence
        .split_once("要我")
        .is_some_and(|(_, step)| WIDE_STEPS_NOT_TAKEN.iter().any(|word| step.contains(word)));
    let specific = flat.contains(" is there ")
        && (flat.contains(" specific ") || flat.contains(" particular "));
    !not_taken
        && !wide
        && !specific
        && !CHOICES.iter().any(|choice| flat.contains(choice))
        && (has(&flat, &OFFERED) || WIDE_OFFERED.iter().any(|phrase| sentence.contains(phrase)))
}

fn steps_after(flat: &str, leads: &[&str], steps: &[&str]) -> bool {
    leads.iter().any(|lead| {
        flat.split(lead).skip(1).any(|rest| {
            steps.iter().any(|step| {
                rest.strip_prefix(step)
                    .is_some_and(|rest| rest.starts_with(' '))
            })
        })
    })
}

pub(crate) fn sentences(text: &str) -> impl Iterator<Item = &str> {
    text.lines()
        .flat_map(str::split_sentence_bounds)
        .filter(|sentence| sentence.contains(char::is_alphanumeric))
}

pub(crate) fn sentence(text: &str) -> String {
    let last = sentences(text).last().unwrap_or(text);
    cut(last.trim_matches(|mark: char| mark.is_whitespace() || "-*#>_\"'".contains(mark)))
}

const NEGATORS: [&str; 6] = ["nothing", "no", "not", "never", "nobody", "none"];

pub(crate) fn holds_ask(sentence: &str) -> bool {
    before_ask(&flat(sentence)).is_some()
}

fn before_ask(flat: &str) -> Option<String> {
    ASKS.iter()
        .filter_map(|phrase| flat.find(&format!(" {phrase} ")))
        .min()
        .and_then(|at| flat.get(..at).map(|before| format!("{before} ")))
}

fn denies(sentence: &str) -> bool {
    denies_flat(&flat(sentence))
}

fn denies_flat(flat: &str) -> bool {
    before_ask(flat).is_some_and(|before| {
        before
            .split(' ')
            .any(|word| NEGATORS.contains(&word) || word.ends_with("n't"))
    })
}

const OFFERS: [&str; 7] = [
    "if you'd",
    "if you like",
    "if you need",
    "if you prefer",
    "if you want",
    "if you would",
    "if you tell",
];

const WIDE_OFFERS: [&str; 10] = [
    "如果有",
    "如果需要",
    "如果想",
    "如果你想",
    "如果您想",
    "如果你需要",
    "如果您需要",
    "如果你要",
    "若",
    "場合",
];

fn asks_plainly(sentence: &str) -> bool {
    let holds = |phrases: &[&str]| phrases.iter().any(|phrase| sentence.contains(phrase));
    let flat = flat(sentence);
    let asks = before_ask(&flat).is_some()
        && !denies_flat(&flat)
        && !has(&flat, &OFFERS)
        && !is_offer(sentence);
    asks || (holds(&WIDE_ASKS) && !holds(&WIDE_OFFERS))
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
    let rest = line.get(digits..).unwrap_or("");
    line.starts_with(['•', '('])
        || line
            .strip_prefix(['-', '*', '+'])
            .is_some_and(|rest| rest.starts_with(char::is_whitespace))
        || (digits > 0 && rest.starts_with(['.', ')']))
}

pub(crate) fn without_urls(line: &str) -> Cow<'_, str> {
    if !line.contains("://") {
        return Cow::Borrowed(line);
    }
    line.split_inclusive(char::is_whitespace)
        .filter(|word| !word.contains("://"))
        .collect()
}

pub(crate) fn without_inline_code(text: &str) -> Cow<'_, str> {
    if !text.contains('`') {
        return Cow::Borrowed(text);
    }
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
pub(crate) mod tests {
    use super::*;

    pub(crate) const UNSURE: &str = "Ready when you are.";

    pub(crate) fn unsure(asked: &str) -> String {
        format!("{asked}{}", format!(" {UNSURE}").repeat(24))
    }

    fn settled(text: &str) -> Option<Verdict> {
        plain_rules(text).or_else(|| put(&weigh::last_sentences(text)))
    }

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
                "Merged.\n\nWhich branch do you want next?",
                asks("Which branch do you want next?"),
            ),
            (
                "I am blocked on you: need your login.",
                asks("I am blocked on you: need your login."),
            ),
            ("See https://x.test/a?b=1 for the build.", Verdict::Reports),
            ("```\nlet a = b ? c : d;\n```\nDone.", Verdict::Reports),
            ("Merged. You can run `just check` now.", Verdict::Reports),
            ("Is it ready？\n", asks("Is it ready？")),
            (
                "Merged. Let me know if you'd like a test for it.",
                Verdict::Reports,
            ),
            ("The page is live. What's next?", Verdict::Reports),
            ("Merged.\n\nAnything else?", Verdict::Reports),
            (
                "The button now reads \"Delete this page?\"",
                Verdict::Reports,
            ),
            (
                "Tell me which port to use.",
                asks("Tell me which port to use."),
            ),
            (
                "Both are built. Say go and I'll push them.",
                asks("Say go and I'll push them."),
            ),
        ] {
            assert_eq!(rules(text), expected, "{text}");
        }
    }

    #[test]
    fn a7180a_a_cut_inside_a_code_block_still_skips_the_code() {
        let code = "let port = take(which, option)?;\n".repeat(200);
        assert_eq!(
            rules(&format!("```rust\n{code}```\n\nThe port is read once now.")),
            Verdict::Reports
        );
        assert_eq!(
            rules(&format!("```rust\n{code}```\n\nShould I ship it?")),
            asks("Should I ship it?")
        );
    }

    #[test]
    fn a7180j_a_question_shows_at_once_whatever_follows_it() {
        for (text, label) in [
            (
                "Which color should the button have? Blue keeps the theme, green stands out.",
                "Which color should the button have?",
            ),
            (
                "The page needs a name.\n\nWhich name do you want for it?\n\n```\ntimer\nclock\n```\n\nBoth are free.",
                "Which name do you want for it?",
            ),
            (
                "**Which menu do you want to keep?**\n\nIt still opens, and two pages link to it.",
                "Which menu do you want to keep?",
            ),
            (
                "Should I:\n1. Fix it now\n2. Leave it\n\nBoth keep the tests green.",
                "Should I:",
            ),
            (
                "All set.\n\n```\nBuild: ok\nPages: 3\n\nShould I publish them now?\n```",
                "Should I publish them now?",
            ),
        ] {
            assert_eq!(plain_rules(text), None, "{text}");
            assert_eq!(rules(text), asks(label), "{text}");
        }
    }

    #[test]
    fn a7180a_an_offer_to_fix_a_found_problem_asks() {
        for (text, label) in [
            (
                "Found it: the cache is never cleared. Shall I fix it?",
                "Shall I fix it?",
            ),
            (
                "The old price stays because the cache is never cleared. Want me to fix that?",
                "Want me to fix that?",
            ),
            (
                "Two links lead nowhere.\n\nWould you like me to fix them now?",
                "Would you like me to fix them now?",
            ),
        ] {
            assert_eq!(plain_rules(text), Some(asks(label)), "{text}");
        }
    }

    #[test]
    fn a7180a_a_question_that_names_its_answer_is_no_offer() {
        for (text, label) in [
            (
                "Three files moved. What would you like the folder to be called?",
                "What would you like the folder to be called?",
            ),
            (
                "Could you clarify which page you'd like changed?",
                "Could you clarify which page you'd like changed?",
            ),
            (
                "Want me to draft it here, or would you like it in the wiki?",
                "Want me to draft it here, or would you like it in the wiki?",
            ),
            (
                "The review found four faults.\n\nWant me to address them?",
                "Want me to address them?",
            ),
            (
                "Both parts are drawn up. Want to proceed with the first?",
                "Want to proceed with the first?",
            ),
            ("原因找到了：少了一个字段。要我修吗？", "要我修吗？"),
        ] {
            assert_eq!(plain_rules(text), Some(asks(label)), "{text}");
        }
    }

    #[test]
    fn a7180a_a_step_that_waits_for_the_user_asks() {
        for text in [
            "Ready to push when you want.",
            "Ready for feedback before starting the second half.",
            "Please read the plan, then I'll write the code.",
            "One decision needed before I apply it:\n\n- Keep the old name\n- Take the new one\n\nBoth work.",
            "Answer those two and I write the page.",
            "Once you approve the outline, I'll write the chapters.",
            "Does the old link still matter? Is anyone using it?",
            "如果你同意，我就按这个计划开始。",
            "请告诉我：\n\n1. 用哪个颜色\n2. 放在哪里\n\n这样我可以继续。",
        ] {
            assert!(matches!(settled(text), Some(Verdict::Asks(_))), "{text}");
        }
        for text in [
            "The build is ready to run on your phone.",
            "The page is ready for you to publish when you have time.",
            "I asked for a review before I merged it.",
            "Please feel free to rename it, then I'll never know.",
            "Once you're happy with it, delete the old folder.",
            "如果有问题，请告诉我。",
        ] {
            assert_eq!(settled(text), None, "{text}");
        }
    }

    #[test]
    fn a7180a_a_put_question_asks_whatever_follows_it() {
        for (text, label) in [
            (
                "The search works.\n\nHow long should it wait for an answer?\n\n```\nwait = 5\n```\n\nFive is a guess.",
                "How long should it wait for an answer?",
            ),
            (
                "Two pages share a name. Do you want me to:\n\n- Rename the first\n- Merge them\n\nThe links work in both cases.",
                "Do you want me to:",
            ),
            (
                "Could you run this:\n\n```\nls pages\n```\n\nIt lists what is there.",
                "Could you run this:",
            ),
        ] {
            assert_eq!(plain_rules(text), None, "{text}");
            assert_eq!(settled(text), Some(asks(label)), "{text}");
        }
        for text in [
            "How often should it try? Three times.\n\n```\nretries = 3\n```\n\nThe tests pass.",
            "Should it retry?\n\n```\nretries = 3\n```\n\nYes, three times.",
            "The page now asks \"Should I delete this page?\"\n\n- Keep\n- Delete\n\nBoth buttons work.",
            "An example prompt is: should I keep both?\n\n- yes\n- no\n\nThe page shows it.",
            "What changed?\n\n- The port\n- The name\n\nAll tests pass.",
            "If you want to undo it:\n\n```\ngit revert HEAD\n```\n\nThe branch is pushed.",
        ] {
            assert_eq!(settled(text), None, "{text}");
            assert!(!matches!(rules(text), Verdict::Asks(_)), "{text}");
        }
    }

    #[test]
    fn a7180j_the_reader_and_its_trainer_read_a_message_alike() {
        let read: Vec<serde_json::Value> =
            serde_json::from_str(include_str!("agreement.json")).unwrap();
        assert!(!read.is_empty());
        for message in read {
            let text = message["text"].as_str().unwrap();
            let odds: Vec<f64> = weigh::last_sentences(text)
                .iter()
                .map(|sentence| f64::from(sentence.odds()))
                .collect();
            assert_eq!(serde_json::json!(odds), message["odds"], "{text}");
            let verdict = match rules(text) {
                Verdict::Asks(_) => "asks",
                Verdict::Reports => "reports",
                Verdict::Unclear => "unclear",
            };
            assert_eq!(verdict, message["verdict"], "{text}");
        }
    }

    #[test]
    fn a7180j_a_report_the_rules_leave_stays_idle() {
        for text in [
            "Two ways were open. I took the first, so the cache stays.",
            "Restart the server to see it.",
            "Here is what you asked for.",
            "Let me know if anything else breaks.",
        ] {
            assert_eq!(plain_rules(text), None, "{text}");
            assert_eq!(rules(text), Verdict::Reports, "{text}");
        }
    }

    #[test]
    fn a7180j_a_question_the_agent_answers_itself_is_no_ask() {
        for text in [
            "Why it failed? The port was taken. Fixed.",
            "What caused it? A stale cache. I cleared it.",
            "Did the tests pass? Yes, all of them. The branch is pushed.",
        ] {
            assert_eq!(plain_rules(text), None, "{text}");
            assert_eq!(rules(text), Verdict::Reports, "{text}");
        }
    }

    #[test]
    fn a7180j_an_unsure_reading_never_asks() {
        for text in [UNSURE, &unsure("Keep the cache?")] {
            assert_eq!(rules(text), Verdict::Unclear, "{text}");
        }
    }

    #[test]
    fn a7180a_an_offer_of_work_is_left_to_the_weights() {
        for text in [
            "The parser is fixed. Want me to add a test too?",
            "Would you like a changelog entry as well?",
            "Merged.\n\nDo you want me to clean up the old branch?",
            "All set. What would you like to work on next?",
            "The page is live.\n\nWant me to check the other pages as well?",
            "It is all merged. What do you want me to do now?",
            "If you tell me who hosts it, I can give you the setup for that host.",
        ] {
            assert_eq!(plain_rules(text), None, "{text}");
        }
        assert_eq!(
            rules("The fix is ready and the tests pass. Want me to commit this?"),
            asks("Want me to commit this?")
        );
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
