use contracts::{Actor, Kind};
use rpc::code;
use std::sync::Arc;
use std::time::Duration;
use tokio::time::Instant;

use crate::agent::Runs;
use crate::core::here;
use crate::{Observation, Shared, Slot, StatusSource};

pub(crate) const QUIET: Duration = Duration::from_millis(2000);
const SETTLE: Duration = Duration::from_millis(300);
const POLL: Duration = Duration::from_millis(500);
const BOUND: Duration = Duration::from_secs(20);
const LINES: usize = 20;
const BYTES: usize = 4000;

pub(crate) fn interval() -> tokio::time::Interval {
    let mut interval = tokio::time::interval(POLL);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    interval
}

#[derive(Default)]
pub(crate) struct Stretch {
    seen: Option<(u64, Instant)>,
    asked: bool,
}

pub(crate) fn tail(lines: &[String]) -> String {
    let kept: Vec<&str> = lines
        .iter()
        .map(|line| line.trim_end())
        .filter(|line| !line.trim().is_empty())
        .collect();
    let text = kept
        .iter()
        .skip(kept.len().saturating_sub(LINES))
        .copied()
        .collect::<Vec<_>>()
        .join("\n");
    let mut from = text.len().saturating_sub(BYTES);
    while !text.is_char_boundary(from) {
        from += 1;
    }
    text[from..].to_owned()
}

fn label_of(lines: &[String]) -> Option<String> {
    let mut last = None;
    let mut question = None;
    for line in lines
        .iter()
        .map(|line| line.trim())
        .filter(|l| !l.is_empty())
    {
        last = Some(line);
        if line.ends_with('?') {
            question = Some(line);
        }
    }
    crate::stop_judge::readable(question.or(last)?)
}

impl Shared {
    async fn screen_ask_target(self: &Arc<Self>, id: &str) -> Option<(String, Kind)> {
        let key = id.to_owned();
        self.on_core(here!(), move |shared| match shared.runs().slot(&key) {
            Some(Slot::Running(run))
                if !run.ended()
                    && matches!(
                        run.view().status_source,
                        StatusSource::Program | StatusSource::HooksAndProgram
                    ) =>
            {
                let kind = run.view().status.as_ref()?.kind;
                Some((run.terminal_id().to_owned(), kind))
            }
            _ => None,
        })
        .await
    }

    pub(crate) async fn screen_ask_step(
        self: &Arc<Self>,
        id: &str,
        attempt: &str,
        stretch: &mut Stretch,
    ) {
        let Some((terminal, kind)) = self.screen_ask_target(id).await else {
            return;
        };
        let Ok(screen) = self.terminals.read_screen(&terminal, None) else {
            return;
        };
        let now = Instant::now();
        match stretch.seen {
            Some((offset, _)) if offset != screen.offset => {
                if stretch.asked {
                    self.send_screen(id, attempt, Observation::Output);
                }
                *stretch = Stretch::default();
                stretch.seen = Some((screen.offset, now));
            }
            None => stretch.seen = Some((screen.offset, now)),
            Some((_, since)) => {
                if stretch.asked
                    || now.duration_since(since) < QUIET
                    || matches!(kind, Kind::NeedsYou | Kind::Done | Kind::Error)
                {
                    return;
                }
                stretch.asked = true;
                self.ask_screen(id, attempt, kind, screen);
            }
        }
    }

    pub(crate) fn ask_agy_stop(&self, id: &str, attempt: &str) {
        let Some(shared) = self.me.upgrade() else {
            return;
        };
        let (id, attempt) = (id.to_owned(), attempt.to_owned());
        tokio::spawn(async move {
            tokio::time::sleep(SETTLE).await;
            let Some((terminal, Kind::Idle)) = shared.screen_ask_target(&id).await else {
                return;
            };
            let Ok(screen) = shared.terminals.read_screen(&terminal, None) else {
                return;
            };
            let asks = crate::agy::hook::screen_asks(&screen.lines).or_else(|| {
                shared
                    .wiring
                    .pad_waits(&crate::agy::hook::closing_text(&screen.lines))
            });
            if let Some(label) = asks {
                let asked = Observation::ScreenAsked {
                    from: Kind::Idle,
                    label,
                };
                shared.send_screen(&id, &attempt, asked);
            }
        });
    }

    fn send_screen(&self, id: &str, attempt: &str, observation: Observation) {
        if let Err(err) = self.observe(Actor::daemon(), id, attempt, observation)
            && !matches!(err.code, code::NOT_FOUND | code::CONFLICT)
        {
            log::warn!("agents: {id}: the screen's reading is lost: {err}");
        }
    }

    fn ask_screen(&self, id: &str, attempt: &str, kind: Kind, screen: contracts::terminal::Screen) {
        let Some(shared) = self.me.upgrade() else {
            return;
        };
        let (id, attempt) = (id.to_owned(), attempt.to_owned());
        tokio::spawn(async move {
            let word = serde_json::to_value(kind)
                .ok()
                .and_then(|v| v.as_str().map(str::to_owned))
                .unwrap_or_default();
            let input = format!("kind: {word}\n{}", tail(&screen.lines));
            let answer = shared
                .decide
                .screen_ask(&word, input.as_bytes(), BOUND)
                .await;
            match answer {
                Err(cause) if cause.contains(crate::claude_code::decide::MIDDLE_CAUSE) => {}
                Err(cause) => {
                    log::warn!("agents: {id}: the screen's question is unanswered: {cause}")
                }
                Ok(false) => {}
                Ok(true) => {
                    let Some((terminal, now)) = shared.screen_ask_target(&id).await else {
                        return;
                    };
                    let current = shared.terminals.read_screen(&terminal, None);
                    if now != kind || current.is_ok_and(|c| c.offset != screen.offset) {
                        return;
                    }
                    if let Some(label) = label_of(&screen.lines) {
                        let asked = Observation::ScreenAsked { from: kind, label };
                        shared.send_screen(&id, &attempt, asked);
                    }
                }
            }
        });
    }
}
