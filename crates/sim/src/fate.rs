//! What goes wrong in a run, and what the user does about it.

use crate::stage::Blow;
use crate::town::Town;
use crate::trace::{Note, Trace};
use crate::user::YOU;
use clap::ValueEnum;
use futures::StreamExt;
use futures::future::join_all;
use serde_json::{Value, json};
use sim::{Action, FaultId, when};
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Harm {
    /// `kill -9` just before the effect.
    KillBefore,
    /// `kill -9` halfway through the effect.
    KillDuring,
    /// `kill -9` just after the effect.
    KillAfter,
    /// The user quits the App at that moment, and opens it again some time later.
    Quit,
    /// The machine loses its power, and with it what was not yet on the disk.
    PowerLoss,
    /// The disk is full from then on, for a minute.
    DiskFull,
    /// The machine sleeps for a night.
    Sleep,
    /// The thread that is at the effect stands still for twenty seconds.
    Freeze,
}

impl Harm {
    pub const fn name(self) -> &'static str {
        match self {
            Self::KillBefore => "kill-before",
            Self::KillDuring => "kill-during",
            Self::KillAfter => "kill-after",
            Self::Quit => "quit",
            Self::PowerLoss => "power-loss",
            Self::DiskFull => "disk-full",
            Self::Sleep => "sleep",
            Self::Freeze => "freeze",
        }
    }

    pub const fn plan(self) -> (Action, u32) {
        match self {
            Self::KillBefore => (Action::Kill, when::BEFORE),
            Self::KillDuring => (Action::Kill, when::DURING),
            Self::KillAfter => (Action::Kill, when::AFTER),
            Self::Quit | Self::Sleep => (Action::Park, when::BEFORE),
            Self::PowerLoss => (Action::PowerLoss, when::AFTER),
            Self::DiskFull => {
                let window = Some(Duration::from_secs(60));
                (
                    Action::Fail {
                        errno: libc::ENOSPC,
                        count: None,
                        window,
                    },
                    when::BEFORE,
                )
            }
            Self::Freeze => (Action::Delay(Duration::from_secs(20)), when::BEFORE),
        }
    }

    /// Shows the harm that no one in the world sees happen.
    pub fn show(self, at: Duration, trace: &mut Trace) {
        match self {
            Self::DiskFull => {
                trace.add(at, Note::new(YOU, "run out of room on the disk"));
                let end = at + Duration::from_secs(60);
                trace.add(end, Note::new(YOU, "have room on the disk again"));
            }
            Self::Freeze => trace.add(
                at,
                Note::new(
                    "roundup",
                    "stands still, because the disk takes 20 seconds to answer",
                ),
            ),
            _ => {}
        }
    }

    pub const fn words(self) -> &'static str {
        match self {
            Self::KillBefore | Self::KillDuring | Self::KillAfter => {
                "roundup is stopped dead, without a warning"
            }
            Self::Quit => "you quit roundup in the middle of the work, and open it again later",
            Self::PowerLoss => "the Mac loses its power and starts again",
            Self::DiskFull => "the disk is full for a minute",
            Self::Sleep => "the Mac sleeps for a night",
            Self::Freeze => "roundup stands still for twenty seconds",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Fault {
    pub at: u64,
    pub harm: Harm,
}

/// Plays the harms that the world itself has a part in: what the user does while the Daemon stands at an effect, and
/// what happens after the power was lost.
pub async fn befall(towns: Vec<Rc<Town>>, armed: Vec<(Fault, FaultId)>) {
    let town = &towns[0];
    let mut blows = town.stage.blows();
    while let Some(blow) = blows.next().await {
        match blow {
            Blow::Dark => {
                town.core.forget();
                town.tell(Note::new(
                    YOU,
                    "lose the power: the Mac and everything on it stops, and starts again",
                ));
            }
            Blow::Parked(effect) => {
                let harm = armed.iter().find_map(|(fault, id)| {
                    let stood = town.stage.world.borrow_mut().faults().hit(*id);
                    (stood == Some(effect)).then_some(fault.harm)
                });
                match harm {
                    Some(Harm::Quit) => town.stage.play(quit_and_reopen(towns.clone())),
                    Some(Harm::Sleep) => night(town),
                    other => panic!("the Daemon stands at effect {effect} for {other:?}"),
                }
            }
        }
    }
}

/// Quits the App with all its windows, and opens them again.
async fn quit_and_reopen(towns: Vec<Rc<Town>>) {
    let quits = join_all(towns.iter().map(|town| town.app.quit())).await;
    if quits.contains(&false) {
        return;
    }
    towns[0].stage.pause(2_000..60_000).await;
    towns.iter().for_each(|town| town.app.open());
}

/// The lid is closed for a night.
pub fn night(town: &Town) {
    town.tell(Note::new(
        YOU,
        "close the lid for the night, and open it in the morning",
    ));
    town.stage
        .world
        .borrow()
        .clock()
        .sleep(Duration::from_hours(8));
    town.woke.set(town.wall());
}

/// The user opens the App again when it says that the Daemon does not start.
pub async fn open_again(town: Rc<Town>) {
    loop {
        town.stage.pause(20_000..60_000).await;
        if town.app.gave_up() {
            town.tell(Note::new(YOU, "open roundup again"));
            town.app.open();
        }
    }
}

/// After a restart the App resumes what ended with the machine or the Daemon.
pub async fn resume_ended(town: Rc<Town>) {
    let mut seen = None;
    loop {
        town.stage.sleep(Duration::from_millis(500)).await;
        let pid = town.app.pid();
        if pid.is_none() || pid == seen {
            continue;
        }
        if seen.is_some() {
            let tree = town
                .app
                .ask("rail.tree", json!({}))
                .await
                .unwrap_or_default();
            // An agent whose start was cut off by the crash has a name that no answer told.
            town.learn(&tree);
            let mut ended = Vec::new();
            find_ended(&tree, &mut ended);
            for id in ended {
                drop(town.app.call("agent.resume", json!({"id": id})).await);
            }
        }
        seen = pid;
    }
}

fn find_ended(tree: &Value, found: &mut Vec<String>) {
    match tree {
        Value::Object(fields) => {
            let of = |names: [&str; 2]| names.iter().find_map(|name| fields.get(*name));
            if fields.get("kind").is_some_and(|kind| kind == "agent")
                && of(["endedBy", "ended_by"]).is_some_and(|by| by == "host_died")
                && of(["canResume", "can_resume"]).is_some_and(|can| can == true)
                && let Some(id) = fields.get("id").and_then(Value::as_str)
            {
                found.push(id.to_owned());
            }
            fields.values().for_each(|value| find_ended(value, found));
        }
        Value::Array(items) => items.iter().for_each(|value| find_ended(value, found)),
        _ => {}
    }
}
