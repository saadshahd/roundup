#![allow(dead_code, unused_imports)]

include!("support/panel_host.rs");

const THROWS: &str = r#"export function register(on) {
  on("action", { name: "jira.selected", label: "Selected", args: [{ key: "selected", type: "boolean", required: true }] }, async () => {
    throw new Error("Jira could not be read: boom");
  });
}
"#;

#[tokio::test]
async fn jr29_a_throwing_read_is_not_a_process_exit() {
    let manifest =
        json!({"name": "jira", "module": "index.mjs", "permissions": [], "uses": ["panel"]});
    let fx = Fx::start_with(&manifest, THROWS, &panel()).await;
    let app = fx.app().await;
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let mut refused = None;
    for _ in 0..400 {
        match app
            .request(
                "action.run",
                json!({"name": "jira.selected", "args": [{"key": "selected", "value": "true"}]}),
            )
            .await
        {
            Err(error) if error.message.contains("failed:") => {
                refused = Some(error.message);
                break;
            }
            _ => tick.tick().await,
        };
    }
    let refused = refused.expect("jira.selected never failed");
    assert!(
        refused.contains("failed: Jira could not be read: boom"),
        "{refused}"
    );
    assert!(!refused.contains("its process exited"), "{refused}");
}
