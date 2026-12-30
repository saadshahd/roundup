use contracts::Actor;
use contracts::pad::PadPick;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub name: String,
    pub text: String,
    pub captions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stored {
    pub block: String,
    pub hash: String,
    pub letter: String,
    pub caption: String,
    pub who: Actor,
    pub at: i64,
}

impl From<Stored> for PadPick {
    fn from(stored: Stored) -> Self {
        Self {
            block: stored.block,
            letter: stored.letter,
            caption: stored.caption,
            who: stored.who,
            at: stored.at,
        }
    }
}

fn fence(line: &str) -> Option<(char, usize, &str)> {
    let first = line.chars().next().filter(|c| matches!(c, '`' | '~'))?;
    let run = line.chars().take_while(|c| *c == first).count();
    if run < 3 {
        return None;
    }
    Some((first, run, line[run..].trim()))
}

fn heading(line: &str) -> Option<String> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    if !(1..=6).contains(&hashes) {
        return None;
    }
    let rest = line[hashes..].strip_prefix(' ')?;
    Some(plain(rest.trim().trim_end_matches('#').trim()))
}

fn plain(inline: &str) -> String {
    use pulldown_cmark::{Event, Parser};
    Parser::new(inline)
        .filter_map(|event| match event {
            Event::Text(text) | Event::Code(text) => Some(text.to_string()),
            Event::SoftBreak | Event::HardBreak => Some(" ".to_owned()),
            _ => None,
        })
        .collect()
}

fn caption(line: &str) -> Option<String> {
    line.strip_prefix("--- ").map(|rest| rest.trim().to_owned())
}

pub fn blocks(text: &str) -> Vec<Block> {
    let mut found = Vec::new();
    let mut heading_above: Option<String> = None;
    let mut open: Option<(char, usize, bool, Vec<&str>)> = None;
    for line in text.lines() {
        match open.take() {
            Some((mark, run, is_pick, mut body)) => {
                let closes = fence(line)
                    .is_some_and(|(c, n, rest)| c == mark && n >= run && rest.is_empty());
                if closes {
                    if is_pick {
                        let n = found.len() + 1;
                        let name = match &heading_above {
                            Some(h) => format!("pick {n} under “{h}”"),
                            None => format!("pick {n}"),
                        };
                        let captions = body.iter().filter_map(|l| caption(l)).collect();
                        found.push(Block {
                            name,
                            text: body.join("\n"),
                            captions,
                        });
                    }
                } else {
                    body.push(line);
                    open = Some((mark, run, is_pick, body));
                }
            }
            None => match fence(line) {
                Some((mark, run, info)) => {
                    open = Some((mark, run, info.eq_ignore_ascii_case("pick"), Vec::new()));
                }
                None => {
                    if let Some(h) = heading(line) {
                        heading_above = Some(h);
                    }
                }
            },
        }
    }
    found
}

pub fn hash(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub fn keep(picks: Vec<Stored>, text: &str) -> Vec<Stored> {
    let blocks = blocks(text);
    picks
        .into_iter()
        .filter(|pick| {
            blocks
                .iter()
                .any(|block| block.name == pick.block && hash(&block.text) == pick.hash)
        })
        .collect()
}

pub fn waiting(open: usize) -> String {
    match open {
        1 => "1 pick waits".to_owned(),
        n => format!("{n} picks wait"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pk18_a_heading_with_inline_code_names_the_same_block_in_rupd_and_the_app() {
        let text = "## `/break-ui` report (`origin/main` code audit)\n\n```pick\n--- a\nx\n--- b\ny\n```\n\n## **bold** _it_ [a link](http://x.y)\n\n```pick\n--- a\nx\n--- b\ny\n```\n";
        let names: Vec<String> = blocks(text).into_iter().map(|block| block.name).collect();
        assert_eq!(
            names,
            [
                "pick 1 under “/break-ui report (origin/main code audit)”",
                "pick 2 under “bold it a link”"
            ]
        );
    }

    #[test]
    fn blocks_are_numbered_in_order_and_named_by_the_heading_above() {
        let text = "intro\n\n## Colors\n\n`````pick\nagent: a\n--- Red\n```ts\nx\n```\n--- Blue\n| a |\n`````\n\n````pick\n--- One\n--- Two\n````\n";
        let found = blocks(text);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "pick 1 under “Colors”");
        assert_eq!(found[0].captions, ["Red", "Blue"]);
        assert_eq!(found[1].name, "pick 2 under “Colors”");
    }

    #[test]
    fn a_pick_fence_inside_a_longer_fence_is_no_block() {
        assert!(blocks("````md\n```pick\n--- A\n```\n````\n").is_empty());
    }

    #[test]
    fn a_block_under_no_heading_names_only_its_place() {
        assert_eq!(
            blocks("```pick\n--- A\n--- B\n```").first().unwrap().name,
            "pick 1"
        );
    }
}
