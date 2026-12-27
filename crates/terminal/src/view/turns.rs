use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use contracts::terminal::Turn;
use ghostty_vt::{
    Effects, PointCoord, PointTag, PromptKind, Screen, SemanticPromptEvent, SemanticPromptKind,
    Terminal, TrackedGridRef,
};
use percent_encoding::percent_decode_str;
use url::Url;

use super::lines::row_of;
use super::read_text;

enum Mark {
    Prompt,
    Input,
    Output,
    End(Option<i32>),
    Directory(String),
}

struct Kept {
    first: TrackedGridRef,
    end: Option<TrackedGridRef>,
    exit: Option<i32>,
    cwd: Option<String>,
    command: Option<String>,
}

impl Kept {
    fn lives(&self, terminal: &Terminal) -> bool {
        self.first
            .point(PointTag::Screen)
            .is_some_and(|at| terminal.row_in_prompt(PointTag::Screen, at.y) == Ok(true))
    }
}

#[derive(Default)]
pub(crate) struct Turns {
    heard: Arc<Mutex<Vec<Mark>>>,
    kept: VecDeque<Kept>,
    typing: Option<TrackedGridRef>,
    directory: Option<String>,
    changes: u64,
}

impl Turns {
    pub(crate) fn listen(&self, effects: &mut Effects) {
        let heard = Arc::clone(&self.heard);
        effects.semantic_prompt = Some(Box::new(move |event| {
            if let (Some(mark), Ok(mut heard)) = (mark_of(&event), heard.lock()) {
                heard.push(mark);
            }
        }));
        let heard = Arc::clone(&self.heard);
        effects.pwd_changed = Some(Box::new(move |url| {
            if let (Some(path), Ok(mut heard)) = (directory_of(url), heard.lock()) {
                heard.push(Mark::Directory(path));
            }
        }));
    }

    pub(crate) fn changes(&self) -> u64 {
        self.changes
    }

    pub(crate) fn rewrapped(&mut self) {
        self.changes += u64::from(!self.kept.is_empty());
    }

    pub(crate) fn settle(&mut self, terminal: &Terminal) {
        let heard = match self.heard.lock() {
            Ok(mut heard) => std::mem::take(&mut *heard),
            Err(_) => return,
        };
        for mark in heard {
            self.take(terminal, mark);
        }
    }

    fn take(&mut self, terminal: &Terminal, mark: Mark) {
        if let Mark::Directory(path) = mark {
            self.directory = Some(path);
            return;
        }
        if terminal.active_screen() != Ok(Screen::Primary) {
            return;
        }
        let Ok(cursor) = terminal.cursor() else {
            return;
        };
        let at = PointCoord {
            x: cursor.x,
            y: u32::from(cursor.y),
        };
        let Ok(here) = terminal.tracked_grid_ref(PointTag::Active, at) else {
            return;
        };
        self.forget_erased(terminal);
        match mark {
            Mark::Prompt => self.start(terminal, at, here),
            Mark::Input => self.typing = Some(here),
            Mark::Output => self.run(terminal, &here),
            Mark::End(exit) => {
                if let Some(turn) = self.open() {
                    turn.end = Some(here);
                    turn.exit = exit;
                }
            }
            Mark::Directory(_) => {}
        }
        self.changes += 1;
    }

    fn start(&mut self, terminal: &Terminal, at: PointCoord, first: TrackedGridRef) {
        let row = row_of(&first);
        if self.open().is_some_and(|open| row_of(&open.first) == row) {
            return;
        }
        while self
            .kept
            .back()
            .is_some_and(|turn| row_of(&turn.first) >= row)
        {
            self.kept.pop_back();
        }
        if let Some(open) = self.open() {
            open.end = terminal.tracked_grid_ref(PointTag::Active, at).ok();
        }
        self.kept.push_back(Kept {
            first,
            end: None,
            exit: None,
            cwd: None,
            command: None,
        });
    }

    fn run(&mut self, terminal: &Terminal, here: &TrackedGridRef) {
        let typed = self.typing.take();
        let cwd = self.directory.clone();
        if let Some(turn) = self.open() {
            turn.cwd = cwd;
            turn.command = typed.and_then(|from| typed_between(terminal, &from, here));
        }
    }

    fn open(&mut self) -> Option<&mut Kept> {
        self.kept.back_mut().filter(|turn| turn.end.is_none())
    }

    fn forget_erased(&mut self, terminal: &Terminal) {
        while self.kept.front().is_some_and(|turn| !turn.lives(terminal)) {
            self.kept.pop_front();
        }
        while self.kept.back().is_some_and(|turn| !turn.lives(terminal)) {
            self.kept.pop_back();
        }
    }

    pub(crate) fn read(&mut self, terminal: &Terminal, oldest: u64) -> Vec<Turn> {
        if terminal.active_screen() == Ok(Screen::Primary) {
            self.kept.retain(|turn| turn.lives(terminal));
        }
        self.kept
            .iter()
            .filter_map(|turn| {
                let first = row_of(&turn.first)?;
                let last = turn.end.as_ref().map(|end| {
                    end.point(PointTag::Screen)
                        .map(|at| u64::from(at.y).saturating_sub(u64::from(at.x == 0)))
                        .map_or(first, |last| last.max(first))
                });
                Some(Turn {
                    first: oldest + first,
                    last: last.map(|last| oldest + last),
                    exit: turn.exit,
                    cwd: turn.cwd.clone(),
                    command: turn.command.clone(),
                })
            })
            .collect()
    }
}

fn mark_of(event: &SemanticPromptEvent) -> Option<Mark> {
    match event.kind {
        SemanticPromptKind::PromptStart => {
            (event.prompt_kind == PromptKind::Primary).then_some(Mark::Prompt)
        }
        SemanticPromptKind::InputStart => Some(Mark::Input),
        SemanticPromptKind::OutputStart => Some(Mark::Output),
        SemanticPromptKind::CommandEnd => Some(Mark::End(event.exit_code)),
    }
}

fn directory_of(url: &str) -> Option<String> {
    let url = Url::parse(url).ok().filter(|url| url.scheme() == "file")?;
    let path = percent_decode_str(url.path()).decode_utf8().ok()?;
    Some(path.into_owned())
}

fn typed_between(
    terminal: &Terminal,
    from: &TrackedGridRef,
    to: &TrackedGridRef,
) -> Option<String> {
    let from = from.point(PointTag::Screen)?;
    let to = to.point(PointTag::Screen)?;
    let last = match to.x.checked_sub(1) {
        Some(x) => PointCoord { x, y: to.y },
        None => PointCoord {
            x: terminal.cols().ok()?.checked_sub(1)?,
            y: to.y.checked_sub(1)?,
        },
    };
    let typed = ((from.y, from.x) <= (last.y, last.x))
        .then(|| read_text(terminal, from, last))?
        .ok()?;
    Some(typed.trim().to_owned()).filter(|typed| !typed.is_empty())
}
