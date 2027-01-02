use crate::program_turn::Dialog;

const ASK: &str = "Implement this plan?";
const FIRST_CHOICE: &str = "1. Yes, implement this plan";
const DIALOG_LINES: usize = 12;

pub(super) const PLAN: Dialog = Dialog {
    label: ASK,
    shown: asks_about_the_plan,
};

fn asks_about_the_plan(lines: &[String]) -> bool {
    let shown: Vec<&str> = lines
        .iter()
        .map(|line| line.trim())
        .filter(|line| !line.is_empty())
        .collect();
    let bottom = shown
        .get(shown.len().saturating_sub(DIALOG_LINES)..)
        .unwrap_or_default();
    bottom
        .iter()
        .zip(bottom.iter().skip(1))
        .any(|(ask, below)| {
            *ask == ASK
                && below
                    .trim_start_matches(['›', ' '])
                    .starts_with(FIRST_CHOICE)
        })
}
