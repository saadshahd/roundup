use super::*;

pub const MAX_BODY_BYTES: usize = 8192;

pub(crate) fn fit_context(context: &str, prompt_len: usize) -> Option<String> {
    let framing = claude_code::CONTEXT_START.len() + "\n</roundup-context>".len();
    let room = MAX_BODY_BYTES.saturating_sub(prompt_len + framing);
    if context.len() <= room {
        return Some(context.to_owned());
    }
    let lines: Vec<&str> = context.lines().collect();
    (1..lines.len()).rev().find_map(|kept| {
        let cut = format!(
            "{}\nand {} more open Jobs",
            lines
                .iter()
                .take(kept)
                .copied()
                .collect::<Vec<_>>()
                .join("\n"),
            lines.len() - kept
        );
        (cut.len() <= room).then_some(cut)
    })
}
