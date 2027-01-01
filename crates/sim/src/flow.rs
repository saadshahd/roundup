use crate::ledger::Kind;
use crate::town::{Act, Town};
use crate::user::User;
use clap::ValueEnum;
use std::rc::Rc;
use std::time::Duration;

mod send_restart;

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
#[value(rename_all = "snake_case")]
pub enum Scenario {
    SendRestart,
}

impl Scenario {
    pub fn name(self) -> String {
        let value = self.to_possible_value().expect("no scenario is hidden");
        value.get_name().to_owned()
    }

    pub async fn play(self, town: Rc<Town>) {
        match self {
            Self::SendRestart => send_restart::send_restart(town).await,
        }
    }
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

async fn end(user: &User, minutes: u64, names: &[&str]) {
    user.0.stage.after(Duration::from_mins(minutes)).await;
    user.see_to(names).await;
    for name in names {
        if !user.0.children(name).is_empty() {
            let text = format!("{name}, what have your agents done?");
            user.prompt(name, &text, vec![Act::Work(1, 5)]).await;
        }
    }
    for _ in 0..3 {
        user.0.stage.after(Duration::from_mins(1)).await;
        if !user.see_to(names).await {
            break;
        }
    }
}
