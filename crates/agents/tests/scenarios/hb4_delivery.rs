use std::time::Duration;

use crate::common::until_holds;
use crate::steer::{RECORD, idle_over, paste, signal, steer, until_typed};

#[tokio::test]
async fn hb4_a_delivery_is_never_joined_to_unsent_user_typing() {
    let drafting = RECORD.replace(
        "exec cat >",
        "printf '\\342\\224\\202 > half a sentence'; exec cat >",
    );
    let (f, id) = idle_over(&drafting, Duration::from_secs(30)).await;
    let terminal = f.tree().await.into_iter().find(|n| n.id == id).unwrap();
    let terminal = terminal.terminal_id().unwrap().to_owned();
    until_holds("the draft is on screen", || {
        f.terminals
            .read_screen(&terminal, None)
            .is_ok_and(|screen| screen.lines.join("\n").contains("half a sentence"))
    })
    .await;
    let call = steer(&f, &id, "run the tests");

    let text = format!("\n{}", paste("run the tests"));
    assert_eq!(until_typed(&f, text.len()).await, text);
    signal(&f, &id, "UserPromptSubmit").await;
    call.await.unwrap().unwrap();
}
