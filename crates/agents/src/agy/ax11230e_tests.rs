use super::hook::screen_asks;
use super::launch::CLI_FALLBACK;

fn screen(rows: &[&str]) -> Vec<String> {
    rows.iter().map(|row| (*row).to_owned()).collect()
}

#[test]
fn ax11230e_an_agy_stop_that_offers_options_is_needs_you() {
    let lines = screen(&[
        "I found two ways to fix the flaky test.",
        "A) retry the request  B) pin the clock  C) skip it",
        "Which do you want?",
        "╭──────────────╮",
        "│ ❯            │",
        "╰──────────────╯",
    ]);
    assert_eq!(
        screen_asks(&lines).as_deref(),
        Some("asks: Which do you want?")
    );
}

#[test]
fn ax11230e_an_agy_stop_that_only_reports_stays_idle() {
    let lines = screen(&[
        "Fixed the flaky test and pushed the branch.",
        "Waiting on CI to finish.",
        "╭──────────────╮",
        "│ ❯            │",
        "╰──────────────╯",
    ]);
    assert_eq!(screen_asks(&lines), None);
}

#[test]
fn ax11230e_the_agy_door_instructions_name_ask_question() {
    assert!(CLI_FALLBACK.contains("`ask_question`"));
}

#[test]
fn qc7_an_agy_status_row_under_a_question_is_not_the_label() {
    let lines = screen(&[
        "I found two ways to fix the flaky test.",
        "Which do you want?",
        "◔ Context 41% · 76k tokens · gemini",
        "╭──────────────╮",
        "│ ❯            │",
        "╰──────────────╯",
    ]);
    assert_eq!(
        screen_asks(&lines).as_deref(),
        Some("asks: Which do you want?")
    );
}
