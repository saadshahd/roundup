use contracts::agent::EndedBy;
use serde_json::json;

use crate::a8473e::end_of;
use crate::common::Fixture;
use crate::resume::CONVERSATION;

const LINE: &str =
    "roundup quit and ended your last turn; the user did not interrupt you. Go on with your order.";

fn fake(dir: &std::path::Path) -> String {
    format!(
        "echo $$ >> {d}/pids; stty raw -echo; printf '\\033]0;\\342\\234\\263 Claude Code\\007'; exec cat >> {d}/typed",
        d = dir.display()
    )
}

async fn pid(out: &tempfile::TempDir, launches: usize) -> String {
    let path = out.path().join("pids");
    crate::common::until_holds(&format!("launch {launches} started"), || {
        std::fs::read_to_string(&path).is_ok_and(|text| text.lines().count() >= launches)
    })
    .await;
    std::fs::read_to_string(&path)
        .unwrap()
        .lines()
        .last()
        .unwrap()
        .to_owned()
}

async fn ended_then_resumed(by: Option<EndedBy>) -> String {
    let out = tempfile::tempdir().unwrap();
    let mut f = Fixture::running(&fake(out.path()));
    let node = f.spawn(None, None).await.unwrap();
    f.session_start(&node.id, CONVERSATION, "startup")
        .await
        .unwrap();
    let pid = pid(&out, 1).await;
    match by {
        Some(EndedBy::UserStop) => {
            f.call("agent.stop", json!({"id": node.id})).await.unwrap();
        }
        by => {
            if let Some(by) = by {
                f.agents.note_shutdown(by);
            }
            std::process::Command::new("kill")
                .args(["-9", &pid])
                .status()
                .unwrap();
        }
    }
    let (end, _) = end_of(&mut f, &node.id).await;
    assert_eq!(by.map_or(EndedBy::HostDied, |_| end.ended_by), end.ended_by);
    let before = f.attempt(&node.id).await;
    {
        let f = std::sync::Arc::new(f);
        let (id, other) = (node.id.clone(), std::sync::Arc::clone(&f));
        let call = tokio::spawn(async move { other.resume(&id).await });
        f.until_attempt_changed(&node.id, &before).await;
        pid_of_second(&out).await;
        f.session_start(&node.id, CONVERSATION, "resume")
            .await
            .unwrap();
        call.await.unwrap().unwrap();
    }
    let typed = out.path().join("typed");
    crate::common::until_holds("the resume's input is typed", || {
        std::fs::read_to_string(&typed).is_ok_and(|text| !text.is_empty())
    })
    .await;
    std::fs::read_to_string(&typed).unwrap()
}

async fn pid_of_second(out: &tempfile::TempDir) {
    pid(out, 2).await;
}

#[tokio::test]
async fn raq1_a_resume_after_an_app_quit_tells_the_agent_to_go_on() {
    let typed = ended_then_resumed(Some(EndedBy::AppQuit)).await;
    assert_eq!(typed.matches(LINE).count(), 1, "{typed:?}");
}

#[tokio::test]
async fn raq2_only_an_app_quit_end_adds_the_go_on_line() {
    for by in [Some(EndedBy::UserStop), None] {
        let typed = ended_then_resumed(by).await;
        assert!(!typed.contains(LINE), "{by:?}: {typed:?}");
    }
}
