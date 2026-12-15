//! U514: the shell's OSC 133 marks as Turns, ported from `turns.ts`.
//!
//! The engine keeps the rows a mark sits on (its markers follow scrollback and reflow); this module
//! owns the A/B/C/D state machine around them: when a command starts and ends, what it printed and
//! which rows it spans.

use crate::contract::{Screen, TurnRow};

struct Typing {
    /// The absolute row the prompt ended on (`B`).
    at: usize,
    column: usize,
}

struct Turn {
    start: usize,
    /// The absolute row after the output, or `None` while the command still runs.
    end: Option<usize>,
    end_column: usize,
    exit: Option<i64>,
    cwd: Option<String>,
    command: Option<String>,
}

/// The Turns a Terminal's OSC 133 marks drew, oldest first.
#[derive(Default)]
pub struct Turns {
    turns: Vec<Turn>,
    cwd: Option<String>,
    typing: Option<Typing>,
    /// The Turn last selected on its own, an index into `turns` (`extend` selection anchors on it).
    anchor: Option<usize>,
}

/// The rows a selection covers: absolute buffer rows, first and last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SelectRange {
    pub first_row: usize,
    pub last_row: usize,
}

/// The directory an `OSC 7` names (`file://host/path`), or `None` when it is not one. `new URL`
/// accepts only an absolute URL, keeps the path's percent-encoding and never fails silently: a
/// failed `decodeURIComponent` throws, which the TypeScript catches into `null`.
pub fn directory_of(data: &str) -> Option<String> {
    let parsed = url::Url::parse(data).ok()?;

    if parsed.scheme() != "file" {
        return None;
    }

    percent_encoding::percent_decode_str(parsed.path())
        .decode_utf8()
        .ok()
        .map(|decoded| decoded.into_owned())
}

fn exit_of(value: Option<&str>) -> Option<i64> {
    // `Number("")` and a missing value are `null`; anything unparsable is `NaN`, null in JSON too.
    value
        .filter(|text| !text.is_empty())
        .and_then(|text| text.parse::<i64>().ok())
}

/// The text from the end of the prompt to the cursor, where the command starts running.
fn command_text(screen: &dyn Screen, row: usize, column: usize) -> Option<String> {
    let (last, cursor_col) = screen.cursor();
    let mut lines: Vec<String> = Vec::new();

    for at in row..=last {
        let from = if at == row { column } else { 0 };
        let to = if at == last { Some(cursor_col) } else { None };
        let text = screen.line_slice(at, from, to).unwrap_or_default();

        lines.push(text);
    }

    let joined = lines.join("\n");
    let trimmed = joined.trim();

    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

impl Turns {
    pub fn new() -> Self {
        Self::default()
    }

    /// A turn whose end has not come yet.
    fn open(&self) -> Option<usize> {
        let at = self.turns.len().checked_sub(1)?;

        self.turns.get(at)?.end.is_none().then_some(at)
    }

    /// The row after the output, as `turns.ts` reads it live from the cursor.
    fn last_row(&self, turn: &Turn, cursor_row: usize, cursor_col: usize) -> usize {
        match turn.end {
            None => turn.start.max(if cursor_col == 0 {
                cursor_row.saturating_sub(1)
            } else {
                cursor_row
            }),
            Some(end) => turn.start.max(if turn.end_column == 0 {
                end.saturating_sub(1)
            } else {
                end
            }),
        }
    }

    /// Handles one `OSC 133` body, `kind[;value]`, against the screen as it stands. The reply is the
    /// claim the handler makes: `true` consumes the mark, as `turns.ts` does.
    pub fn osc133(&mut self, data: &str, screen: &dyn Screen) -> bool {
        let (kind, value) = data.split_once(';').unwrap_or((data, ""));
        let (row, column) = screen.cursor();

        match kind {
            "A" => {
                // A prompt printed while a command is "running" ends it without an exit code.
                if let Some(previous) = self.open().and_then(|at| self.turns.get_mut(at)) {
                    previous.end = Some(row);
                    previous.end_column = column;
                }

                self.turns.push(Turn {
                    start: row,
                    end: None,
                    end_column: 0,
                    exit: None,
                    cwd: None,
                    command: None,
                });
            }
            "B" => self.typing = Some(Typing { at: row, column }),
            "C" => {
                let open_at = self.open();
                let cwd = self.cwd.clone();
                let command = self
                    .typing
                    .as_ref()
                    .and_then(|typing| command_text(screen, typing.at, typing.column));

                if let Some(turn) = open_at.and_then(|at| self.turns.get_mut(at)) {
                    turn.cwd = cwd;
                    turn.command = command;
                }

                self.typing = None;
            }
            "D" => {
                if let Some(turn) = self.open().and_then(|at| self.turns.get_mut(at)) {
                    turn.end = Some(row);
                    turn.end_column = column;
                    turn.exit = exit_of(Some(value));
                }
            }
            // An unknown mark is consumed and does nothing, as the disposed marker of `turns.ts`.
            _ => {}
        }

        true
    }

    /// An `OSC 7` names the directory; one that is not a `file://` form keeps the last one.
    pub fn osc7(&mut self, data: &str) -> bool {
        self.cwd = directory_of(data).or_else(|| self.cwd.take());

        true
    }

    /// U514: the Turns oldest first, the last row read against the live cursor.
    pub fn rows(&self, screen: &dyn Screen) -> Vec<TurnRow> {
        let (cursor_row, cursor_col) = screen.cursor();

        self.turns
            .iter()
            .map(|turn| TurnRow {
                first: turn.start,
                last: self.last_row(turn, cursor_row, cursor_col),
                exit: turn.exit,
                cwd: turn.cwd.clone(),
                command: turn.command.clone(),
            })
            .collect()
    }

    /// U514: selects Turn `index`'s rows; with `extend`, from the Turn last selected through it, in
    /// order. The caller selects whole lines between the two absolute rows.
    pub fn select_turn(
        &mut self,
        index: usize,
        extend: bool,
        screen: &dyn Screen,
    ) -> Option<SelectRange> {
        self.turns.get(index)?;

        let base = if extend && self.anchor.is_some_and(|anchor| anchor < self.turns.len()) {
            self.anchor.unwrap_or(index)
        } else {
            index
        };
        let (from, to) = if base < index {
            (base, index)
        } else {
            (index, base)
        };
        let (cursor_row, cursor_col) = screen.cursor();

        self.anchor = Some(base);

        Some(SelectRange {
            first_row: self.turns.get(from)?.start,
            last_row: self
                .turns
                .get(to)
                .map_or(index, |turn| self.last_row(turn, cursor_row, cursor_col)),
        })
    }

    /// Drops the Turns whose prompt row has scrolled out of the buffer, as a disposed marker does.
    /// The anchor keeps the Turn it named when that Turn survives.
    pub fn trim(&mut self, first_row: usize) {
        let anchor_start = self
            .anchor
            .and_then(|anchor| self.turns.get(anchor))
            .filter(|turn| turn.start >= first_row)
            .map(|turn| turn.start);

        self.turns.retain(|turn| turn.start >= first_row);
        self.anchor =
            anchor_start.and_then(|start| self.turns.iter().position(|turn| turn.start == start));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A screen of absolute rows, with the cursor the marks run against.
    struct FakeScreen {
        lines: Vec<String>,
        cursor_row: usize,
        cursor_col: usize,
    }

    impl Screen for FakeScreen {
        fn line_trimmed(&self, row: usize) -> Option<String> {
            self.lines.get(row).cloned()
        }

        fn line_slice(&self, row: usize, from_col: usize, to_col: Option<usize>) -> Option<String> {
            let line = self.lines.get(row)?;
            let mut text = line.chars().skip(from_col).collect::<String>();

            if let Some(to) = to_col {
                text = text.chars().take(to.saturating_sub(from_col)).collect();
            }

            Some(text.trim_end().to_owned())
        }

        fn line_full(&self, row: usize) -> Option<String> {
            self.lines.get(row).cloned()
        }

        fn is_wrapped(&self, _row: usize) -> bool {
            false
        }

        fn cursor(&self) -> (usize, usize) {
            (self.cursor_row, self.cursor_col)
        }

        fn cols(&self) -> usize {
            80
        }

        fn rows(&self) -> usize {
            5
        }

        fn base_y(&self) -> usize {
            0
        }

        fn viewport_y(&self) -> usize {
            0
        }
    }

    struct Marked {
        turns: Turns,
        screen: FakeScreen,
    }

    /// Drives one command through the marks the fixture of `u514_turns.test.ts` prints:
    /// `A`, prompt `$ `, `B`, the command and its line break, `C`, the output, then `D`.
    fn command(
        marked: &mut Marked,
        start_row: usize,
        text: &str,
        output: &[&str],
        exit: Option<i64>,
        cwd: Option<&str>,
    ) {
        if let Some(cwd) = cwd {
            marked.turns.osc7(&format!("file://host{cwd}"));
        }

        while marked.screen.lines.len() < start_row {
            marked.screen.lines.push(String::new());
        }

        marked.screen.cursor_row = start_row;
        marked.screen.cursor_col = 0;
        marked.turns.osc133("A", &marked.screen);
        marked.screen.lines.insert(start_row, format!("$ {text}"));
        marked.screen.cursor_col = 2;
        marked.turns.osc133("B", &marked.screen);
        marked.screen.cursor_row = start_row + 1;
        marked.screen.cursor_col = 0;
        marked.turns.osc133("C", &marked.screen);

        for (at, line) in output.iter().enumerate() {
            marked
                .screen
                .lines
                .insert(start_row + 1 + at, (*line).to_owned());
        }

        marked.screen.cursor_row = start_row + 1 + output.len();
        marked.screen.cursor_col = 0;

        if let Some(exit) = exit {
            marked.turns.osc133(&format!("D;{exit}"), &marked.screen);
        }
    }

    type TurnSummary = (usize, usize, Option<i64>, Option<String>, Option<String>);

    fn rows(marked: &Marked) -> Vec<TurnSummary> {
        marked
            .turns
            .rows(&marked.screen)
            .into_iter()
            .map(|row| (row.first, row.last, row.exit, row.cwd, row.command))
            .collect()
    }

    #[test]
    fn u514_a_turn_spans_its_prompt_command_and_output() {
        let mut marked = Marked {
            turns: Turns::new(),
            screen: FakeScreen {
                lines: Vec::new(),
                cursor_row: 0,
                cursor_col: 0,
            },
        };

        command(&mut marked, 0, "ls", &["a", "b"], Some(0), Some("/work"));
        command(&mut marked, 3, "false", &["no"], Some(1), Some("/other"));
        command(&mut marked, 5, "sleep 9", &[], None, Some("/other"));

        // The still-running turn's last row is the row before its empty cursor column.
        assert_eq!(
            rows(&marked),
            vec![
                (
                    0,
                    2,
                    Some(0),
                    Some("/work".to_owned()),
                    Some("ls".to_owned())
                ),
                (
                    3,
                    4,
                    Some(1),
                    Some("/other".to_owned()),
                    Some("false".to_owned())
                ),
                (
                    5,
                    5,
                    None,
                    Some("/other".to_owned()),
                    Some("sleep 9".to_owned())
                ),
            ]
        );
    }

    #[test]
    fn u514_a_prompt_while_running_ends_the_turn_without_an_exit() {
        let mut marked = Marked {
            turns: Turns::new(),
            screen: FakeScreen {
                lines: Vec::new(),
                cursor_row: 0,
                cursor_col: 0,
            },
        };

        command(&mut marked, 0, "sleep 9", &[], None, Some("/work"));
        marked.screen.cursor_row = 3;
        marked.screen.cursor_col = 0;
        // A second A closes the first turn with no D mark.
        marked.turns.osc133("A", &marked.screen);

        assert_eq!(
            rows(&marked)[0],
            (
                0,
                2,
                None,
                Some("/work".to_owned()),
                Some("sleep 9".to_owned())
            )
        );
    }

    #[test]
    fn u514_unmarked_output_after_marks_is_no_turn() {
        let mut marked = Marked {
            turns: Turns::new(),
            screen: FakeScreen {
                lines: Vec::new(),
                cursor_row: 0,
                cursor_col: 0,
            },
        };

        command(&mut marked, 0, "ls", &["a"], Some(0), Some("/work"));
        marked.screen.lines.push("ssh banner".to_owned());
        marked.screen.lines.push("more".to_owned());
        marked.screen.cursor_row = 5;
        marked.screen.cursor_col = 4;

        assert_eq!(rows(&marked).len(), 1);
    }

    #[test]
    fn u514_a_bare_d_mark_parses_no_exit() {
        let mut marked = Marked {
            turns: Turns::new(),
            screen: FakeScreen {
                lines: Vec::new(),
                cursor_row: 0,
                cursor_col: 0,
            },
        };

        command(&mut marked, 0, "ls", &[], None, Some("/work"));
        marked.turns.osc133("D;", &marked.screen);

        assert_eq!(rows(&marked)[0].2, None);
    }

    #[test]
    fn u514_select_turn_picks_one_then_extends_over_the_turns_between() {
        let mut marked = Marked {
            turns: Turns::new(),
            screen: FakeScreen {
                lines: Vec::new(),
                cursor_row: 0,
                cursor_col: 0,
            },
        };

        command(&mut marked, 0, "one", &["1"], Some(0), Some("/work"));
        command(&mut marked, 2, "two", &["2"], Some(0), Some("/work"));
        command(&mut marked, 4, "three", &["3"], Some(0), Some("/work"));

        let first = marked.turns.select_turn(0, false, &marked.screen);
        assert_eq!(
            first,
            Some(SelectRange {
                first_row: 0,
                last_row: 1
            })
        );

        let extended = marked.turns.select_turn(2, true, &marked.screen);
        assert_eq!(
            extended,
            Some(SelectRange {
                first_row: 0,
                last_row: 5
            })
        );

        // Extending back to the middle keeps the first Turn as the anchor.
        let back = marked.turns.select_turn(1, true, &marked.screen);
        assert_eq!(
            back,
            Some(SelectRange {
                first_row: 0,
                last_row: 3
            })
        );

        assert_eq!(marked.turns.select_turn(9, false, &marked.screen), None);
    }

    #[test]
    fn u514_an_osc7_that_is_not_a_file_url_keeps_the_last_cwd() {
        let mut marked = Marked {
            turns: Turns::new(),
            screen: FakeScreen {
                lines: Vec::new(),
                cursor_row: 0,
                cursor_col: 0,
            },
        };

        marked.turns.osc7("file://host/work");
        assert_eq!(directory_of("file://host/work"), Some("/work".to_owned()));
        marked.turns.osc7("not a url");

        command(&mut marked, 0, "ls", &[], Some(0), None);
        assert_eq!(rows(&marked)[0].3, Some("/work".to_owned()));
    }

    #[test]
    fn u514_a_turn_whose_prompt_scrolled_out_is_dropped() {
        let mut marked = Marked {
            turns: Turns::new(),
            screen: FakeScreen {
                lines: Vec::new(),
                cursor_row: 0,
                cursor_col: 0,
            },
        };

        command(&mut marked, 0, "one", &[], Some(0), Some("/work"));
        command(&mut marked, 1, "two", &[], Some(0), Some("/work"));
        marked.turns.select_turn(0, false, &marked.screen);
        marked.turns.trim(1);

        assert_eq!(rows(&marked).len(), 1);
        // The anchor turn is gone, so the next plain selection starts fresh.
        let next = marked.turns.select_turn(0, true, &marked.screen);
        assert_eq!(
            next,
            Some(SelectRange {
                first_row: 1,
                last_row: 1
            })
        );
    }
}
