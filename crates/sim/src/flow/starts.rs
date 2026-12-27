use super::{end, report, spawn, work};
use crate::fate;
use crate::town::{Act, Town};
use crate::user::User;
use serde_json::{Value, json};
use std::rc::Rc;

/// The user writes in the App's bar, with the Workstream's name in front: twice while its lead is busy, once at rest.
pub async fn ask_bar(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let busy = vec![work(30, 90)];
    if user.open_workstream("Abe", &draw(), busy).await.is_none() {
        return;
    }
    town.stage.pause(5_000..20_000).await;
    for _ in 0..2 {
        user.ask("Abe", &draw(), vec![work(5, 30)]).await;
        town.stage.pause(500..5_000).await;
    }
    town.stage.pause(100_000..200_000).await;
    user.ask("Abe", &draw(), vec![work(1, 5)]).await;
    end(&user, 3, &["Abe"]).await;
}

/// Three Todos get a Workstream each: one now, one after the first Todo is done, and one that the user does not wait for.
pub async fn todos(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let now = json!({"kind": "now"});
    let Some(first) = user
        .start_todo("Tess", &draw(), now, vec![work(20, 60)])
        .await
    else {
        return;
    };
    let after = json!({"kind": "afterTodo", "todo": first});
    for name in ["Toby", "Troy"] {
        town.stage.pause(1_000..10_000).await;
        user.start_todo(name, &draw(), after.clone(), vec![work(5, 30)])
            .await;
    }
    town.stage.pause(5_000..30_000).await;
    if let Some(id) = user.find("Troy").await {
        drop(
            town.app
                .call("workstream.startNow", json!({"workstream": id}))
                .await,
        );
    }
    town.stage.pause(30_000..60_000).await;
    for _ in 0..5 {
        let done = town.app.call("todo.complete", json!({"id": first})).await;
        if done.is_ok() || !town.app.served().await {
            break;
        }
        town.stage.pause(2_000..10_000).await;
    }
    end(&user, 4, &["Tess", "Toby", "Troy"]).await;
}

/// The user changes the first order that an agent keeps, and starts the agent again with the new one.
pub async fn new_order(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    if !user.open_mode("Moss", &draw(), vec![work(10, 60)]).await {
        return;
    }
    for _ in 0..2 {
        town.stage.pause(20_000..90_000).await;
        user.change_mode("Moss", &draw(), vec![work(5, 30)]).await;
    }
    end(&user, 4, &["Moss"]).await;
}

/// An agent hands its work to a new one, which takes its place, and ends.
pub async fn hand_over(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let hal = Act::HandOver {
        name: "Hal".to_owned(),
        text: draw(),
        then: vec![work(20, 60), report("The build is ready.")],
    };
    let hope = vec![spawn("Hans", draw(), vec![work(5, 30), hal]), work(5, 20)];
    if user.open_workstream("Hope", &draw(), hope).await.is_none() {
        return;
    }
    town.stage.pause(40_000..90_000).await;
    user.prompt("Hope", &draw(), vec![work(1, 5)]).await;
    end(&user, 4, &["Hope", "Hal"]).await;
}

/// In the evening the user calls it a day, and in the morning new agents pick up the work from the notes of the old ones:
/// one that the user started by itself, and one in a Workstream.
pub async fn next_day(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let work = || vec![work(10, 60)];
    let Some(dave) = user.open_workstream("Dave", &draw(), work()).await else {
        return;
    };
    let names = ["Dan", "Dot"];
    for (name, parent) in names.into_iter().zip([None, Some(&*dave)]) {
        user.start_agent(name, parent, &draw(), work()).await;
    }
    town.stage.pause(60_000..120_000).await;
    let notes = user.call_it_a_day("project").await;
    fate::night(&town);
    town.stage.pause(5_000..20_000).await;
    user.pick_up("project", &names, &notes, work()).await;
    end(&user, 4, &["Dave", "Continues Dan", "Continues Dot"]).await;
}

/// The user removes an agent that has work waiting, sees that this was wrong, and gets it back.
pub async fn removed(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let remo = vec![
        spawn(
            "Rex",
            draw(),
            vec![work(60, 120), report("The third shelf is ready.")],
        ),
        work(5, 60),
    ];
    if user.open_workstream("Remo", &draw(), remo).await.is_none() {
        return;
    }
    town.stage.pause(20_000..60_000).await;
    user.prompt("Rex", &draw(), vec![work(5, 30)]).await;
    town.stage.pause(500..5_000).await;
    let Some(id) = user.find("Rex").await else {
        return;
    };
    let call = json!({"id": id, "operation": "the user's first removal"});
    let gone = user.call("rail.remove", call, "remove Rex").await;
    town.stage.pause(1_000..8_000).await;
    if let Some(Value::Object(deletion)) = gone.map(|gone| gone["deletion"].clone()) {
        let call = json!({"project": deletion["project"], "operation": deletion["operation"]});
        user.call("rail.restore", call, "bring Rex back").await;
        town.stage.pause(5_000..20_000).await;
        user.prompt("Rex", &draw(), vec![work(5, 30)]).await;
    }
    end(&user, 4, &["Remo", "Rex"]).await;
}
