use super::{end, report, spawn, tell, work};
use crate::ledger::Kind;
use crate::town::Town;
use crate::user::User;
use std::rc::Rc;

/// A user starts a lead agent and it starts two others; orders, notes and a report go between all of them while the
/// Daemon may be stopped at any moment.
pub async fn send_restart(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let note = |to, then| tell(Kind::Note, to, draw(), then);
    let ada = vec![
        work(5, 30),
        note("Lead", vec![work(1, 5)]),
        work(3, 20),
        report("It is finished, and three pages changed."),
    ];
    let ben = vec![
        work(5, 60),
        note("Ada", vec![work(1, 10)]),
        report("It is finished, and nothing else had to change."),
    ];
    let lead = vec![
        spawn("Ada", draw(), ada),
        work(2, 10),
        spawn("Ben", draw(), ben),
        work(2, 10),
    ];
    if user.open_workstream("Lead", &draw(), lead).await.is_none() {
        return;
    }
    town.stage.pause(5_000..40_000).await;
    let then = vec![work(1, 20), note("Ada", vec![work(1, 5)])];
    user.prompt("Lead", &draw(), then).await;
    town.stage.pause(1_000..30_000).await;
    user.send(Kind::Note, "Ada", &draw(), vec![work(1, 5)])
        .await;
    town.stage.pause(1_000..30_000).await;
    user.prompt("Ada", &draw(), vec![work(1, 5)]).await;
    end(&user, 2, &["Lead", "Ada", "Ben"]).await;
}
