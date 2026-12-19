use super::*;

fn names_after(source: &str, prefixes: &[&str], end: &[char]) -> Vec<String> {
    let mut names: Vec<String> = source
        .lines()
        .filter_map(|line| {
            let rest = prefixes
                .iter()
                .find_map(|prefix| line.trim_start().strip_prefix(prefix))?;
            let name = rest.split(end).next()?;
            name.starts_with("gpu_terminal_").then(|| name.to_owned())
        })
        .collect();
    names.sort();
    names
}

#[test]
fn gtc1_one_list_names_every_gpu_terminal_command() {
    let mut listed: Vec<String> = command_list::COMMANDS
        .iter()
        .map(|c| (*c).to_owned())
        .collect();
    listed.sort();
    let defined = names_after(
        include_str!("commands.rs"),
        &["pub(crate) fn ", "pub(crate) async fn "],
        &['(', '<'],
    );
    assert_eq!(listed, defined, "commands.rs against command_list.rs");
    let typed = names_after(
        include_str!("../../../src/terminal/nativeProtocol.ts"),
        &[""],
        &[':'],
    );
    assert_eq!(listed, typed, "nativeProtocol.ts against command_list.rs");
}
