const PICK_PHRASES: [&str; 4] = [
    "choose one of",
    "pick one of",
    "let me know which",
    "tell me which",
];

pub(super) fn pick_line(tail: &str) -> Option<&str> {
    let line = tail.lines().rev().find(|line| !line.trim().is_empty())?;
    let lower = line.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric() && c != ',')
        .filter(|word| !word.is_empty())
        .collect();
    let letters = words.windows(2).any(|pair| {
        matches!(pair, [first, second] if *first == "pick" && second.len() == 2
            && second.ends_with(',') && second.starts_with(|c: char| c.is_ascii_alphabetic()))
    });
    let pick_or = words.windows(4).any(|quad| {
        matches!(quad, [first, second, third, fourth] if *first == "pick"
            && second.len() == 1 && *third == "or" && fourth.starts_with(|c: char| c.is_ascii_alphabetic()))
    });
    let pick_one = words.first() == Some(&"pick") && words.get(1) == Some(&"one");
    let which_of_you = lower.contains("which of") && words.contains(&"you");
    (letters
        || pick_or
        || pick_one
        || which_of_you
        || PICK_PHRASES.iter().any(|phrase| lower.contains(phrase)))
    .then_some(line)
}

#[cfg(test)]
mod tests {
    use crate::stop_judge::{Verdict, rules};

    #[test]
    fn ay30_pick_a_or_b_and_pick_one_are_needs_you() {
        for text in [
            "Done.\n\nPick A or B.",
            "Done.\n\nPick one.",
            "Done.\n\nPick one of these.",
        ] {
            assert!(matches!(rules(text), Verdict::Asks(_)), "{text}");
        }
    }

    #[test]
    fn ay30_a_bare_which_of_in_a_report_stays_idle() {
        for text in [
            "Done.\n\nwhich of the tests failed",
            "Done.\n\nThe log shows which of the tests failed.",
        ] {
            assert!(!matches!(rules(text), Verdict::Asks(_)), "{text}");
        }
        for text in ["Tell me which of A or B.", "Which of A or B do you want"] {
            assert!(matches!(rules(text), Verdict::Asks(_)), "{text}");
        }
    }
}
