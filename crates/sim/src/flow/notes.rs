use super::{end, report, spawn, tell, work};
use crate::ledger::Kind;
use crate::town::{Act, Town, YOU};
use crate::user::User;
use std::rc::Rc;

pub async fn questions(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let ask = |to: &str, then| tell(Kind::Question, to, draw(), then);
    let answer = |to: &str| Act::Answer {
        to: to.to_owned(),
        text: draw(),
    };
    let quade = vec![
        work(5, 30),
        ask("Quinn", vec![work(1, 10), answer("Quade")]),
        work(1, 20),
    ];
    let quinn = vec![
        spawn("Quade", draw(), quade),
        work(2, 20),
        ask("Quade", vec![work(1, 5)]),
        work(2, 60),
    ];
    if user
        .open_workstream("Quinn", &draw(), quinn)
        .await
        .is_none()
    {
        return;
    }
    town.stage.pause(30_000..90_000).await;
    let then = vec![work(1, 10), answer(YOU)];
    user.send(Kind::Question, "Quade", &draw(), then).await;
    end(&user, 3, &["Quinn", "Quade"]).await;
}

pub async fn ask_person(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let amy = vec![
        work(2, 20),
        tell(Kind::Question, YOU, draw(), Vec::new()),
        work(2, 60),
    ];
    if user.open_workstream("Amy", &draw(), amy).await.is_none() {
        return;
    }
    town.stage.pause(30_000..90_000).await;
    user.reply("Amy", &draw(), vec![work(1, 5)]).await;
    town.stage.pause(30_000..60_000).await;
    user.prompt("Amy", &draw(), vec![work(1, 5)]).await;
    end(&user, 3, &["Amy"]).await;
}

pub async fn queue(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let busy = || vec![work(30, 90), work(30, 60)];
    if user
        .open_workstream("Hugo", &draw(), busy())
        .await
        .is_none()
    {
        return;
    }
    town.stage.pause(5_000..15_000).await;
    let mut given = Vec::new();
    for _ in 0..4 {
        given.push(user.prompt("Hugo", &draw(), busy()).await);
        town.stage.pause(500..8_000).await;
    }
    if let Some(order) = given[1] {
        user.take_back(order).await;
    }
    town.stage.pause(500..30_000).await;
    if let Some(order) = given[2]
        && user.take_back(order).await
    {
        user.prompt("Hugo", &draw(), vec![work(1, 5)]).await;
    }
    town.stage.pause(60_000..200_000).await;
    for _ in 0..2 {
        user.send(Kind::Note, "Hugo", &draw(), vec![work(1, 5)])
            .await;
    }
    user.take_all_back("Hugo").await;
    user.prompt("Hugo", &draw(), vec![work(1, 5)]).await;
    end(&user, 6, &["Hugo"]).await;
}

pub async fn urgent(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let ulf = vec![
        work(5, 40),
        tell(Kind::Urgent, "Uma", draw(), vec![work(1, 5)]),
        work(5, 10),
        report("The check is done."),
    ];
    let uma = vec![
        spawn("Ulf", draw(), ulf),
        work(10, 40),
        work(10, 40),
        work(10, 40),
    ];
    if user.open_workstream("Uma", &draw(), uma).await.is_none() {
        return;
    }
    town.stage.pause(8_000..40_000).await;
    user.send(Kind::Urgent, "Uma", &draw(), vec![work(5, 20)])
        .await;
    town.stage.pause(5_000..60_000).await;
    user.press("agent.interrupt", "Uma", "stop its turn").await;
    town.stage.pause(500..5_000).await;
    user.prompt("Uma", &draw(), vec![work(5, 20)]).await;
    town.stage.pause(20_000..60_000).await;
    user.send(Kind::Urgent, "Uma", &draw(), vec![work(1, 5)])
        .await;
    end(&user, 3, &["Uma", "Ulf"]).await;
}
