//! U7889a: the view's lines that equal a printed command, a wrapped long line as one, ported from
//! `playLines.ts`. The commands come from the Agent's record, never from how the screen looks: a
//! line that equals none, however it is coloured, gets nothing.

use crate::contract::{PlayLineMatch, Screen};

type Logical = (usize, usize, String);

fn spelled(text: &str, commands: &std::collections::HashSet<String>) -> Option<String> {
    let line = text.trim();

    // An indent and a leading `$ ` are not part of the command.
    for candidate in [line, line.strip_prefix("$ ").unwrap_or(line)] {
        if !candidate.is_empty() && commands.contains(candidate) {
            return Some((*candidate).to_owned());
        }
    }

    None
}

/// The view's rows grouped as the lines they wrap: first and last absolute row, and the text. A row
/// that continues into the next fills the pane, so every row but the last keeps its trailing cells.
fn logical_lines(screen: &dyn Screen) -> Vec<Logical> {
    let viewport_y = screen.viewport_y();
    let end = viewport_y + screen.rows();
    let mut first = viewport_y;

    while first > 0 && screen.is_wrapped(first) {
        first -= 1;
    }

    let mut logical: Vec<Logical> = Vec::new();

    while first < end {
        let mut last = first;
        let mut text = String::new();

        while screen.is_wrapped(last + 1) {
            text.push_str(&screen.line_full(last).unwrap_or_default());
            last += 1;
        }

        text.push_str(&screen.line_full(last).unwrap_or_default());
        logical.push((first, last, text));
        first = last + 1;
    }

    logical
}

/// A line ending in `\` joins the next, as the record's command does; the longest chain that spells
/// a command wins. Returns the chain's last line and the command it spells.
fn chain(
    logical: &[Logical],
    at: usize,
    commands: &std::collections::HashSet<String>,
) -> Option<(usize, String)> {
    let mut joined = String::new();
    let mut best: Option<(usize, String)> = None;
    let mut to = at;

    while let Some(line) = logical.get(to) {
        let text = line.2.trim();
        let open = text.ends_with('\\');
        // The first line's leading `$ ` is already stripped by `spelled`; a joined line strips its own.
        let head = if to == at {
            text
        } else {
            text.strip_prefix("$ ").unwrap_or(text)
        };
        let part = head.strip_suffix('\\').unwrap_or(head).trim();

        joined = if to == at {
            part.to_owned()
        } else {
            format!("{joined} {part}")
        };

        if !open {
            if let Some(command) = spelled(&joined, commands) {
                best = Some((to, command));
            }

            break;
        }

        to += 1;
    }

    best
}

/// The command the line at `at` starts, with the last logical line it runs to: a lone line's own
/// spelling beats a chain's.
fn resolve(
    logical: &[Logical],
    at: usize,
    commands: &std::collections::HashSet<String>,
) -> Option<(String, usize)> {
    let start = logical.get(at)?;
    let joined = chain(logical, at, commands);
    let single = if joined.as_ref().is_none_or(|(up_to, _)| *up_to == at) {
        spelled(&start.2, commands)
    } else {
        None
    };

    let up_to = joined.as_ref().map_or(at, |(up_to, _)| *up_to);
    let command = single.or_else(|| joined.map(|(_, command)| command))?;

    Some((command, up_to))
}

/// U7889a: the view's lines that equal one of `printed`, the commands an Agent printed; a wrapped
/// line is one. A line whose match is unsure gets none.
pub fn play_lines(screen: &dyn Screen, printed: &[String]) -> Vec<PlayLineMatch> {
    if printed.is_empty() {
        return Vec::new();
    }

    let commands: std::collections::HashSet<String> = printed.iter().cloned().collect();
    let viewport_y = screen.viewport_y();
    let end = viewport_y + screen.rows();
    let logical = logical_lines(screen);
    let mut found: Vec<PlayLineMatch> = Vec::new();

    let mut at = 0;

    while at < logical.len() {
        let Some((command, up_to)) = resolve(&logical, at, &commands) else {
            at += 1;

            continue;
        };

        let top = logical
            .get(at)
            .map_or(viewport_y, |line| line.0.max(viewport_y));
        let last = logical.get(up_to).map_or(0, |line| line.1);

        // A negative span would draw nothing; the TypeScript hands one over and the view drops it.
        if last >= viewport_y && last >= top {
            found.push(PlayLineMatch {
                row: top - viewport_y,
                span: last.min(end.saturating_sub(1)).saturating_sub(top) + 1,
                command,
            });
        }

        at = up_to + 1;
    }

    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A viewport of 20-column rows; each entry is one row's text and whether it wraps into the next.
    struct View {
        rows: Vec<(String, bool)>,
        viewport_y: usize,
    }

    impl Screen for View {
        fn line_trimmed(&self, row: usize) -> Option<String> {
            self.line_full(row).map(|text| text.trim_end().to_owned())
        }

        fn line_slice(&self, row: usize, from_col: usize, to_col: Option<usize>) -> Option<String> {
            self.line_full(row).map(|text| {
                let mut text = text.chars().skip(from_col).collect::<String>();

                if let Some(to) = to_col {
                    text = text.chars().take(to.saturating_sub(from_col)).collect();
                }

                text.trim_end().to_owned()
            })
        }

        fn line_full(&self, row: usize) -> Option<String> {
            self.rows.get(row).map(|(text, _)| text.clone())
        }

        fn is_wrapped(&self, row: usize) -> bool {
            self.rows.get(row).is_some_and(|(_, wrapped)| *wrapped)
        }

        fn cursor(&self) -> (usize, usize) {
            (0, 0)
        }

        fn cols(&self) -> usize {
            20
        }

        fn rows(&self) -> usize {
            10
        }

        fn base_y(&self) -> usize {
            0
        }

        fn viewport_y(&self) -> usize {
            self.viewport_y
        }
    }

    const LONG: &str = "ls -la /usr/local/bin /usr/local/lib /opt/x";

    /// Chunks each printed line into 20-column rows: a continuation row fills the pane, the last
    /// row of a line keeps its own width, exactly as the pane's rows hold them.
    fn view(rows: &[&str]) -> View {
        let mut grid: Vec<(String, bool)> = Vec::new();

        for text in rows {
            let chars: Vec<char> = text.chars().collect();
            let mut at = 0;

            loop {
                let end = (at + 20).min(chars.len());
                let mut piece: String = chars[at..end].iter().collect();

                while piece.chars().count() < 20 {
                    piece.push(' ');
                }

                grid.push((piece, at > 0));

                if end == chars.len() {
                    break;
                }

                at = end;
            }
        }

        View {
            rows: grid,
            viewport_y: 0,
        }
    }

    fn matches(view: &View, printed: &[&str]) -> Vec<(usize, usize, String)> {
        play_lines(
            view,
            &printed
                .iter()
                .map(|text| (*text).to_owned())
                .collect::<Vec<_>>(),
        )
        .into_iter()
        .map(|found| (found.row, found.span, found.command))
        .collect()
    }

    #[test]
    fn u7889a_a_screen_line_matches_only_a_printed_command_wrapped_or_not() {
        let screen = view(&[
            "prose",
            "ollama run inkling-2-mini",
            "ollama run inkling",
            "ls",
            LONG,
        ]);
        let found = matches(&screen, &["ollama run inkling-2-mini", "ls", LONG]);

        // 25 and 43 columns wrap into 2 and 3 rows of the 20-column grid.
        assert_eq!(
            found,
            vec![
                (1, 2, "ollama run inkling-2-mini".to_owned()),
                (4, 1, "ls".to_owned()),
                (5, 3, LONG.to_owned()),
            ]
        );
        assert!(matches(&screen, &[]).is_empty());
    }

    #[test]
    fn u7889a_one_play_mark_per_shell_line_and_none_in_prose() {
        let brew = "brew upgrade ollama && brew services restart ollama";
        let screen = view(&[
            "Run this:",
            &format!("  {brew}"),
            "  ollama run inkling-2-mini",
            "  const x = 1;",
            "ollama run something else",
        ]);
        let found = matches(&screen, &[brew, "ollama run inkling-2-mini"]);

        assert_eq!(
            found,
            vec![
                (1, 3, brew.to_owned()),
                (4, 2, "ollama run inkling-2-mini".to_owned())
            ]
        );
    }

    #[test]
    fn u7889a_one_play_mark_spans_a_command_the_record_joined_from_continued_lines() {
        let screen = view(&["cargo build \\", "  --release"]);

        assert_eq!(
            matches(&screen, &["cargo build --release"]),
            vec![(0, 2, "cargo build --release".to_owned())]
        );
    }

    #[test]
    fn u7889a_an_indent_and_a_leading_dollar_are_not_part_of_the_command() {
        let screen = view(&["$ ls", "    $ ls", "ls"]);

        assert_eq!(
            matches(&screen, &["ls"]),
            vec![
                (0, 1, "ls".to_owned()),
                (1, 1, "ls".to_owned()),
                (2, 1, "ls".to_owned())
            ]
        );
    }

    #[test]
    fn u7889a_a_chain_that_ends_open_spells_nothing() {
        // A chain whose last line never completes the command gets nothing.
        let screen = view(&["cargo build \\", "--rel"]);

        assert!(matches(&screen, &["cargo build --release"]).is_empty());

        // A chain that joins through an empty line still spells, and its span runs to that line.
        let joined = view(&["cargo build \\", "--release \\"]);

        assert_eq!(
            matches(&joined, &["cargo build --release"]),
            vec![(0, 3, "cargo build --release".to_owned())]
        );
    }

    #[test]
    fn u7889a_a_view_scrolled_into_scrollback_reports_rows_from_its_top() {
        let mut screen = view(&[
            "one", "ls", "three", "ls", "five", "six", "seven", "eight", "nine", "ten",
        ]);

        screen.viewport_y = 3;

        assert_eq!(matches(&screen, &["ls"]), vec![(0, 1, "ls".to_owned())]);
    }

    #[test]
    fn u7889a_a_command_wrapping_above_the_view_gets_a_mark_on_its_visible_rows() {
        // The command's first row sits above the viewport; its last row is still in view.
        let screen = View {
            rows: vec![
                ("cargo build --releas".to_owned(), false),
                ("e".to_owned(), true),
                ("pad".to_owned(), false),
            ],
            viewport_y: 1,
        };

        assert_eq!(
            matches(&screen, &["cargo build --release"]),
            vec![(0, 1, "cargo build --release".to_owned())]
        );
    }
}
