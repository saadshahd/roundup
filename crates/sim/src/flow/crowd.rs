use super::{end, report, spawn, tell, wake, work};
use crate::ledger::Kind;
use crate::town::Town;
use crate::user::User;
use futures::future::join_all;
use std::rc::Rc;

/// Four children end soon after each other, and their parent has to hear of each.
pub async fn digests(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let children = ["Dana", "Dirk", "Dean", "Daisy"];
    let mut dora: Vec<_> = children
        .iter()
        .map(|name| {
            let words = format!("{name} is ready, and all is well.");
            spawn(name, draw(), vec![work(10, 60), report(&words)])
        })
        .collect();
    dora.push(work(5, 60));
    if user.open_workstream("Dora", &draw(), dora).await.is_none() {
        return;
    }
    town.stage.pause(60_000..120_000).await;
    let again = "Dirk is ready once more, after a second look.";
    user.prompt("Dirk", &draw(), vec![work(5, 30), report(again)])
        .await;
    end(&user, 3, &["Dora", "Dana", "Dirk", "Dean", "Daisy"]).await;
}

/// One text for four agents, sent to all of them at the same moment, and another one later.
pub async fn many(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let names = ["Mia", "Max", "Mona", "Milo"];
    for name in names {
        let begun = user.open_workstream(name, &draw(), vec![work(5, 60)]).await;
        if begun.is_none() {
            return;
        }
    }
    for _ in 0..2 {
        town.stage.pause(5_000..60_000).await;
        let text = draw();
        join_all(names.map(|name| user.prompt(name, &text, vec![work(5, 40)]))).await;
    }
    end(&user, 3, &names).await;
}

/// Each agent starts the next one, and what the deepest has found goes up from parent to parent.
pub async fn deep_tree(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let theo = vec![
        work(20, 60),
        tell(Kind::Note, "Tina", draw(), vec![work(1, 10)]),
        report("The deepest part is ready."),
    ];
    let tara = vec![
        spawn("Theo", draw(), theo),
        work(5, 30),
        wake(
            &["Theo"],
            30,
            vec![work(5, 30), report("The third part is ready.")],
        ),
    ];
    let tom = vec![
        spawn("Tara", draw(), tara),
        wake(
            &["Tara"],
            40,
            vec![work(5, 30), report("The outer part is ready.")],
        ),
    ];
    let tina = vec![
        spawn("Tom", draw(), tom),
        wake(&["Tom"], 50, vec![work(5, 30)]),
    ];
    if user.open_workstream("Tina", &draw(), tina).await.is_none() {
        return;
    }
    town.stage.pause(60_000..120_000).await;
    user.prompt("Tara", &draw(), vec![work(5, 30)]).await;
    end(&user, 4, &["Tina", "Tom", "Tara", "Theo"]).await;
}
