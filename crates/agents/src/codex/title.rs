use crate::program_turn::TurnMove;

const ACTION: &str = "Action Required";
const SPINNER: std::ops::RangeInclusive<char> = '\u{2800}'..='\u{28ff}';

pub(super) fn retitled(before: &str, after: &str) -> Option<TurnMove> {
    let dismissed = is_asking(before) && is_working(after);
    (dismissed || has_left_thread(before, after)).then_some(TurnMove::AskDropped)
}

fn is_asking(title: &str) -> bool {
    let activity = title.split(" | ").next();
    activity.is_some_and(|activity| activity.ends_with(ACTION))
}

fn is_working(title: &str) -> bool {
    title.starts_with(|first| SPINNER.contains(&first)) && !is_asking(title)
}

fn has_left_thread(before: &str, after: &str) -> bool {
    let (before, project) = (without_activity(before), without_activity(after));
    let thread = before.strip_suffix(project);
    !project.is_empty() && thread.is_some_and(|thread| thread.ends_with(" | "))
}

fn without_activity(title: &str) -> &str {
    match title.split_once(" | ") {
        Some((_, rest)) if is_asking(title) => rest,
        _ => title.trim_start_matches(|first| SPINNER.contains(&first) || first == ' '),
    }
}
