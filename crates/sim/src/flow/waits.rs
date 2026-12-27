use super::{end, report, spawn, wake, work};
use crate::app::Failure;
use crate::fate;
use crate::ledger::{Answer, Kind, Wait};
use crate::town::{Act, Town};
use crate::trace::Note;
use crate::user::{User, YOU};
use serde_json::json;
use std::rc::Rc;

/// An agent waits for one child, for either of two, for one with a time that it then changes, and for one that takes
/// longer than the time it gave.
pub async fn wakes(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let either = Wait {
        names: vec!["Walt".to_owned(), "Wim".to_owned()],
        any: true,
        minutes: 30,
        due: None,
    };
    let walt = vec![work(20, 90), report("The first part is ready.")];
    let wim = vec![work(200, 500), report("The second part is ready.")];
    let once_more = vec![work(1, 5), wake(&["Wim", "Walt"], 30, vec![work(1, 5)])];
    let wanda = vec![
        spawn("Walt", draw(), walt),
        spawn("Wim", draw(), wim),
        wake(&["Walt"], 20, vec![work(1, 5)]),
        Act::Wake {
            wait: either,
            then: vec![work(1, 5)],
        },
        wake(&["Wim"], 60, Vec::new()),
        work(1, 90),
        wake(&["Wim"], 2, once_more),
    ];
    if user
        .open_workstream("Wanda", &draw(), wanda)
        .await
        .is_none()
    {
        return;
    }
    end(&user, 14, &["Wanda", "Walt", "Wim"]).await;
}

/// The lid is closed while an agent waits, and the time that it gave is over before it opens again.
pub async fn night(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let nick = vec![work(900, 1200), report("The long part is ready.")];
    let once_more = vec![work(1, 5), wake(&["Nick"], 45, vec![work(1, 5)])];
    let nora = vec![spawn("Nick", draw(), nick), wake(&["Nick"], 60, once_more)];
    if user.open_workstream("Nora", &draw(), nora).await.is_none() {
        return;
    }
    town.stage.pause(60_000..180_000).await;
    fate::night(&town);
    end(&user, 25, &["Nora", "Nick"]).await;
}

/// The user tells an agent to go on without the one it waits for.
pub async fn ended_wait(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let vic = vec![work(300, 500), report("The slow part is ready.")];
    let vera = vec![
        spawn("Vic", draw(), vic),
        wake(&["Vic"], 30, vec![work(1, 5)]),
    ];
    if user.open_workstream("Vera", &draw(), vera).await.is_none() {
        return;
    }
    town.stage.pause(60_000..120_000).await;
    end_wait(&user, "Vera").await;
    end(&user, 8, &["Vera", "Vic"]).await;
}

/// Presses Stop on the wait that the agent's row shows. When roundup confirms it, the wake must not come any more, and one
/// note tells the agent instead (scenarios/agent-waits.md, AW3).
async fn end_wait(user: &User, name: &str) {
    let town = &user.0;
    let (Some(id), Some(wait)) = (user.find(name).await, user.shown_wait(name).await) else {
        return;
    };
    town.tell(Note::new(YOU, "stop the wait").to(name));
    let call = json!({"id": id, "wait": wait["id"]});
    let answer = match town.app.call("agent.wait_end", call).await {
        Ok(reply) if reply["already_ended"] == true => return,
        Ok(reply) => {
            town.take_back_wakes(name, true);
            Answer::Accepted(reply)
        }
        Err(Failure::Refused(why)) => Answer::Refused(why),
        Err(why) => {
            town.take_back_wakes(name, false);
            Answer::Unknown(format!("{why:?}"))
        }
    };
    let text = format!(
        "You stopped the wait on {}. Go on without it.",
        wait["name"].as_str().unwrap_or_default()
    );
    let note = town.give(YOU, name, Kind::Note, &text, vec![work(1, 5)]);
    town.answer(note, answer);
}
