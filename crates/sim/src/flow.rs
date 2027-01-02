use crate::ledger::{Kind, Wait};
use crate::town::{Act, Town};
use crate::user::User;
use clap::ValueEnum;
use futures::future::{LocalBoxFuture, join_all};
use std::rc::Rc;
use std::time::Duration;

mod crowd;
mod hands;
mod notes;
mod send_restart;
mod starts;
mod waits;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub enum Scenario {
    SendRestart,
    Wakes,
    Night,
    EndedWait,
    Questions,
    AskUser,
    Queue,
    Urgent,
    Digests,
    Many,
    ByHand,
    DeepTree,
    AskBar,
    Todos,
    NewOrder,
    HandOver,
    NextDay,
    Removed,
    TwoProjects,
    Mixed,
}

const STORIES: [Scenario; 18] = [
    Scenario::SendRestart,
    Scenario::Wakes,
    Scenario::Night,
    Scenario::EndedWait,
    Scenario::Questions,
    Scenario::AskUser,
    Scenario::Queue,
    Scenario::Urgent,
    Scenario::Digests,
    Scenario::Many,
    Scenario::ByHand,
    Scenario::DeepTree,
    Scenario::AskBar,
    Scenario::Todos,
    Scenario::NewOrder,
    Scenario::HandOver,
    Scenario::NextDay,
    Scenario::Removed,
];

impl Scenario {
    pub fn name(self) -> String {
        let value = self.to_possible_value().expect("no scenario is hidden");
        value.get_name().to_owned()
    }

    pub const fn projects(self) -> usize {
        match self {
            Self::TwoProjects | Self::Mixed => 2,
            _ => 1,
        }
    }

    pub fn play(self, towns: Vec<Rc<Town>>) -> LocalBoxFuture<'static, ()> {
        let town = Rc::clone(&towns[0]);
        match self {
            Self::SendRestart => Box::pin(send_restart::send_restart(town)),
            Self::Wakes => Box::pin(waits::wakes(town)),
            Self::Night => Box::pin(waits::night(town)),
            Self::EndedWait => Box::pin(waits::ended_wait(town)),
            Self::Questions => Box::pin(notes::questions(town)),
            Self::AskUser => Box::pin(notes::ask_person(town)),
            Self::Queue => Box::pin(notes::queue(town)),
            Self::Urgent => Box::pin(notes::urgent(town)),
            Self::Digests => Box::pin(crowd::digests(town)),
            Self::Many => Box::pin(crowd::many(town)),
            Self::ByHand => Box::pin(hands::by_hand(town)),
            Self::DeepTree => Box::pin(crowd::deep_tree(town)),
            Self::AskBar => Box::pin(starts::ask_bar(town)),
            Self::Todos => Box::pin(starts::todos(town)),
            Self::NewOrder => Box::pin(starts::new_order(town)),
            Self::HandOver => Box::pin(starts::hand_over(town)),
            Self::NextDay => Box::pin(starts::next_day(town)),
            Self::Removed => Box::pin(starts::removed(town)),
            Self::TwoProjects => some(2, towns),
            Self::Mixed => some(3, towns),
        }
    }
}

fn some(count: usize, towns: Vec<Rc<Town>>) -> LocalBoxFuture<'static, ()> {
    let mut stories = STORIES.to_vec();
    let plays = (0..count).map(|at| {
        let story = towns[0].stage.between(0..stories.len() as u64);
        let story = stories.swap_remove(story as usize);
        story.play(vec![Rc::clone(&towns[at % towns.len()])])
    });
    let plays = join_all(plays.collect::<Vec<_>>());
    Box::pin(async move { drop(plays.await) })
}

fn work(from: u64, to: u64) -> Act {
    Act::Work(from, to)
}

fn report(text: &str) -> Act {
    Act::Report(text.to_owned())
}

fn tell(kind: Kind, to: &str, text: String, then: Vec<Act>) -> Act {
    Act::Tell {
        to: to.to_owned(),
        kind,
        text,
        then,
    }
}

fn spawn(name: &str, text: String, then: Vec<Act>) -> Act {
    Act::Spawn {
        name: name.to_owned(),
        text,
        then,
    }
}

fn wake(names: &[&str], minutes: u64, then: Vec<Act>) -> Act {
    let names = names.iter().map(|name| (*name).to_owned()).collect();
    let wait = Wait {
        names,
        minutes,
        ..Wait::default()
    };
    Act::Wake { wait, then }
}

const UNCONFIRMED_MINUTES: u32 = 16;
const LAST_LOOKS: u32 = 8;

async fn ask_about_children(user: &User, name: &str) {
    let number = user.0.ledger.borrow().orders.len();
    let text = format!("{name}, what have your agents done ({number})?");
    user.prompt(name, &text, vec![Act::Work(1, 5)]).await;
}

async fn end(user: &User, minutes: u64, names: &[&str]) {
    user.0.stage.after(Duration::from_mins(minutes)).await;
    user.see_to(names).await;
    for name in names {
        if !user.0.children(name).is_empty() {
            ask_about_children(user, name).await;
        }
    }
    for _ in 0..LAST_LOOKS {
        user.0.stage.after(Duration::from_mins(1)).await;
        user.see_to(names).await;
        for name in names {
            if user.0.waits_for_a_report(name) {
                ask_about_children(user, name).await;
            }
        }
    }
    for _ in 0..UNCONFIRMED_MINUTES {
        if !user.waits_unsaid().await {
            break;
        }
        user.0.stage.after(Duration::from_mins(1)).await;
    }
}
