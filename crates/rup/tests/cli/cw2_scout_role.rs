use super::*;

#[tokio::test]
async fn cw2_role_scout_points_to_the_scout_flag() {
    let project = start_daemon().await;
    let run = on(&project.socket);
    let output = run
        .rup(&["agent", "spawn", "/tmp", "--role", "scout"])
        .await;
    assert_eq!(code(&output), 2);
    let text = err(&output);
    assert!(
        text.contains("`scout` is not a role") && text.contains("`--scout`"),
        "{text}"
    );
}

#[tokio::test]
async fn cw2_spawn_help_says_scout_is_a_flag_not_a_role() {
    let project = start_daemon().await;
    let run = on(&project.socket);
    let help = out(&run.rup(&["agent", "spawn", "--help"]).await);
    let help = help.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(
        help.contains("`scout` is a flag, not a role: `--scout` starts a read-only scout"),
        "{help}"
    );
}
