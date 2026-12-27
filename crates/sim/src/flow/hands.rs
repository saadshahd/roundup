use super::{end, report, spawn, work};
use crate::ledger::Kind;
use crate::town::Town;
use crate::user::User;
use serde_json::json;
use std::rc::Rc;

/// The user stops an agent, writes to it while it is stopped, resumes it, and gives the lead another model.
pub async fn by_hand(town: Rc<Town>) {
    let user = User(Rc::clone(&town));
    let draw = || town.deck.draw();
    let rolf = vec![work(60, 120), report("The hand work is ready.")];
    let ruth = vec![work(20, 60), report("The small work is ready.")];
    let rita = vec![
        spawn("Rolf", draw(), rolf),
        spawn("Ruth", draw(), ruth),
        work(5, 60),
    ];
    if user.open_workstream("Rita", &draw(), rita).await.is_none() {
        return;
    }
    town.stage.pause(20_000..60_000).await;
    user.press("agent.stop", "Rolf", "stop it").await;
    town.stage.pause(500..5_000).await;
    user.send(Kind::Note, "Rolf", &draw(), vec![work(1, 5)])
        .await;
    town.stage.pause(500..20_000).await;
    user.prompt("Rolf", &draw(), vec![work(5, 30)]).await;
    user.send(Kind::Note, "Rita", &draw(), vec![work(1, 5)])
        .await;
    if let Some(id) = user.find("Rita").await {
        let model = json!({"id": id, "model": "sonnet", "effort": null, "confirmed": true});
        drop(town.app.call("agent.setModel", model).await);
    }
    town.stage.pause(5_000..20_000).await;
    user.prompt("Rita", &draw(), vec![work(5, 30)]).await;
    end(&user, 3, &["Rita", "Rolf", "Ruth"]).await;
}
