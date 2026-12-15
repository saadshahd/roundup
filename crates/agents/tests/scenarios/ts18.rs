use std::time::Duration;

use contracts::Kind;

use crate::common::{Fixture, status_of};

async fn shown(screen: &str) -> (Kind, String) {
    let mut f = Fixture::running(&format!("printf '{screen}\\n'\nsleep 60"));
    f.agents = f
        .agents
        .with_channel_wait(true)
        .with_first_prompt_bound(Duration::from_secs(60));
    let node = f.spawn(None, Some("build it")).await.unwrap();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let tree = f.tree().await;
    let status = status_of(&tree, &node.id);
    (status.kind, status.label.clone())
}

#[tokio::test]
async fn ts18_the_external_claude_md_imports_question_is_needs_you() {
    for (screen, label) in [
        (
            "Allow external CLAUDE.md file imports?",
            "Allow external CLAUDE.md file imports?",
        ),
        (
            "Allow external CLAUDE.md imports?",
            "Allow external CLAUDE.md imports?",
        ),
        (
            "│ allow EXTERNAL claude.md imports? │",
            "allow EXTERNAL claude.md imports?",
        ),
    ] {
        assert_eq!(
            shown(screen).await,
            (Kind::NeedsYou, label.to_owned()),
            "{screen}"
        );
    }
}

#[tokio::test]
async fn ts18_a_claude_md_mention_is_not_a_question() {
    let (kind, label) = shown("CLAUDE.md  README.md  src").await;
    assert_eq!((kind, label.as_str()), (Kind::Working, "starting"));
}
