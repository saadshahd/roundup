use super::*;

pub async fn interrupt_rows(run: &Run) {
    let main = peer(run, "esc-main").await;
    main.signal(
        run,
        json!({"hook_event_name":"PermissionRequest","tool_name":"Bash"}),
    )
    .await;
    assert_eq!(main.rail_kind(run).await, "needs-you");
    main.signal(run, json!({"hook_event_name":"Interrupt"}))
        .await;
    assert_eq!(
        main.rail_kind(run).await,
        "idle",
        "Interrupt ends a main-thread wait"
    );

    let helper = peer(run, "esc-helper").await;
    helper
        .signal(
            run,
            json!({"hook_event_name":"PermissionRequest","tool_name":"Bash","agent_id":"h1"}),
        )
        .await;
    helper
        .signal(run, json!({"hook_event_name":"Interrupt"}))
        .await;
    assert_eq!(
        helper.rail_kind(run).await,
        "needs-you",
        "Interrupt without the helper's agent_id leaves its wait"
    );
    helper
        .signal(run, json!({"hook_event_name":"Interrupt","agent_id":"h1"}))
        .await;
    assert_ne!(helper.rail_kind(run).await, "needs-you");
}
