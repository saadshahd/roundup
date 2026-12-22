use std::path::Path;
use std::time::Duration;

use agents::claude_code::{Point, Provider};
use contracts::extension::{SetOnParams, SetSettingParams};
use serde_json::{Value, json};

use super::{Fx, extensions, with};
use crate::extensions::decide::Decides;

const DEC: &str = r#"
import { appendFileSync } from "node:fs";
export function register(on) {
  on("decide", async ($, frame) => {
    appendFileSync(new URL("frames.log", import.meta.url), JSON.stringify(frame) + "\n");
    const yes = { kind: "yesNo", id: "asks", yes: 0.9, confidence: 0.95 };
    if (frame.state === "throw") throw new Error("boom");
    if (frame.state === "mistyped") return [{ kind: "score", id: "asks", score: 1, confidence: 1 }];
    if (frame.state === "weight") return [{ ...yes, weight: 9 }];
    return [yes];
  });
}
"#;

fn dec(root: &Path) {
    let dir = extensions(root).join("dec");
    std::fs::create_dir_all(&dir).unwrap();
    let setting =
        |name: &str| json!({"name": name, "label": name, "type": "bool", "default": false});
    let manifest = json!({
        "name": "dec", "module": "index.mjs", "permissions": [], "uses": ["decide"],
        "settings": [setting("stopJudge"), setting("placement"), setting("startScreen"), setting("permissionAdvice")],
    });
    std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.join("index.mjs"), DEC).unwrap();
}

const REACH: &str = r#"
import { appendFileSync } from "node:fs";
export function register(on) {
  on("decide", async ($) => {
    for (const reach of [
      () => $.agents.setAlertLevel({ id: "1", level: "all" }),
      () => $.bus.publish({ topic: "alert.finished" }),
      () => $.ui.toast({ text: "done" }),
    ]) {
      try { await reach(); } catch (error) { appendFileSync(new URL("refused.log", import.meta.url), error.message + "\n"); }
    }
    return [{ kind: "yesNo", id: "asks", yes: 0.9, confidence: 0.95 }];
  });
}
"#;

fn reach(root: &Path) {
    dec(root);
    let dir = extensions(root).join("dec");
    let mut manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("rup-extension.json")).unwrap())
            .unwrap();
    manifest["permissions"] = json!(["agents", "bus", "ui"]);
    std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.join("index.mjs"), REACH).unwrap();
}

fn frames(fx: &Fx) -> Vec<Value> {
    std::fs::read_to_string(extensions(fx.root.path()).join("dec/frames.log"))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

async fn running(fx: &Fx) {
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let on = SetOnParams {
        dir: "dec".into(),
        on: true,
    };
    let loading = loop {
        match fx.daemon.extensions.set_on(&on) {
            Ok(loading) => break loading,
            Err(_) => {
                tick.tick().await;
            }
        }
    };
    loading.await.unwrap();
    for name in ["stopJudge", "placement", "startScreen"] {
        fx.daemon
            .extensions
            .set_setting(
                &fx.daemon,
                SetSettingParams {
                    dir: "dec".into(),
                    name: name.into(),
                    value: json!(true),
                },
            )
            .unwrap();
    }
}

async fn live(fx: &Fx) {
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..200 {
        if fx.daemon.extensions.is_live("ext:dec") {
            return;
        }
        tick.tick().await;
    }
    panic!("dec never ran");
}

fn switch(fx: &Fx, name: &str, on: bool) {
    fx.daemon
        .extensions
        .set_setting(
            &fx.daemon,
            SetSettingParams {
                dir: "dec".into(),
                name: name.into(),
                value: json!(on),
            },
        )
        .unwrap();
}

async fn ask(fx: &Fx, point: Point, state: &str) -> Result<Value, String> {
    Decides(std::sync::Arc::downgrade(&fx.daemon))
        .answer(point, "", "", state.as_bytes(), Duration::from_secs(2))
        .await
}

#[tokio::test]
async fn ed1_decide_is_granted_only_after_attested_approval() {
    let fx = with(dec).await;
    assert!(ask(&fx, Point::StopJudge, "asks?").await.is_err());
    running(&fx).await;
    live(&fx).await;
    let answer = ask(&fx, Point::StopJudge, "Shall I go on?").await.unwrap();
    assert_eq!(answer["question"], "Shall I go on?");
    assert_eq!(answer["confidence"], 0.95);
}

#[tokio::test]
async fn ed1_an_unapproved_extension_receives_no_decide_frame() {
    let fx = with(dec).await;
    let _ = ask(&fx, Point::StopJudge, "asks?").await;
    assert!(frames(&fx).is_empty());
}

#[tokio::test]
async fn ed4_a_decide_frame_carries_typed_questions() {
    let fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    ask(&fx, Point::StopJudge, "done").await.unwrap();
    let frame = &frames(&fx)[0];
    assert_eq!(frame["t"], "decide");
    assert_eq!(frame["point"], "stopJudge");
    assert_eq!(frame["state"], "done");
    assert_eq!(frame["questions"][0]["kind"], "yesNo");
}

#[tokio::test]
async fn ed4_an_unasked_duplicate_or_mistyped_answer_is_ignored_once() {
    let mut fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    fx.problems();
    let started = std::time::Instant::now();
    let answer = ask(&fx, Point::StopJudge, "mistyped").await;
    assert!(answer.unwrap_err().contains("by type"));
    assert!(started.elapsed() < Duration::from_secs(2));
    let problems = fx.problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[tokio::test]
async fn ed6_a_failed_provider_raises_one_problem_and_the_rules_decide() {
    let mut fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    fx.problems();
    let answer = ask(&fx, Point::StopJudge, "throw").await;
    assert!(answer.unwrap_err().contains("boom"));
    let problems = fx.problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].0, "dec");
    assert!(ask(&fx, Point::StopJudge, "again").await.is_ok());
}

#[tokio::test]
async fn ed8_an_answer_carries_no_kind_weight_order_or_alert() {
    let mut fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    fx.problems();
    assert!(ask(&fx, Point::StopJudge, "weight").await.is_err());
    let problems = fx.problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
}

#[tokio::test]
async fn ed10_no_other_point_asks_a_provider() {
    let fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    for point in [Point::Placement, Point::StartScreen] {
        assert!(ask(&fx, point, "x").await.is_err());
    }
    assert!(frames(&fx).is_empty());
}

#[tokio::test]
async fn ed8_the_mc45_and_mc46_refusals_hold_for_a_decide_extension() {
    let fx = with(reach).await;
    running(&fx).await;
    live(&fx).await;
    ask(&fx, Point::StopJudge, "go").await.unwrap();
    let refused =
        std::fs::read_to_string(extensions(fx.root.path()).join("dec/refused.log")).unwrap();
    assert_eq!(refused.matches("not customisable").count(), 3, "{refused}");
}

#[tokio::test]
async fn ed3_a_switch_flip_takes_effect_without_a_restart() {
    let fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    switch(&fx, "stopJudge", false);
    assert!(ask(&fx, Point::StopJudge, "asks?").await.is_err());
    switch(&fx, "stopJudge", true);
    assert!(ask(&fx, Point::StopJudge, "asks?").await.is_ok());
}

async fn permission_prompt(daemon: std::sync::Arc<crate::Daemon>) -> Value {
    let signal = json!({"jsonrpc": "2.0", "id": 1, "method": "agent.signal", "params": {
        "id": "1", "attempt": "1", "payload": {
            "hook_event_name": "PermissionRequest", "tool_name": "Bash",
            "tool_input": {"command": "ls"}}}});
    crate::tests::ask(&daemon, &signal.to_string()).await
}

fn child(root: &Path) {
    std::fs::create_dir_all(root.join("data")).unwrap();
    storage::connect(&root.join("data"))
        .unwrap()
        .execute(
            "INSERT INTO nodes(id,kind,name,parent,ord) VALUES(1,'agent','Child',NULL,0)",
            [],
        )
        .unwrap();
}

#[tokio::test]
async fn ed3_a_restarted_extension_is_asked_while_its_switch_is_on() {
    let fx = with(|root| {
        dec(root);
        let path = extensions(root).join("dec/rup-extension.json");
        let mut manifest: Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        manifest["uses"] = json!(["decide", "service"]);
        std::fs::write(path, manifest.to_string()).unwrap();
        child(root);
    })
    .await;
    fx.daemon.agents.start_for_test("1", None).unwrap();
    running(&fx).await;
    live(&fx).await;
    switch(&fx, "permissionAdvice", true);
    fx.daemon.extensions.restart("dec").await.unwrap();
    live(&fx).await;
    permission_prompt(std::sync::Arc::clone(&fx.daemon)).await;
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..100 {
        if frames(&fx)
            .iter()
            .any(|frame| frame["point"] == "permissionAdvice")
        {
            return;
        }
        tick.tick().await;
    }
    panic!("the restarted dec was never asked");
}

#[test]
fn pva1_a_permission_prompt_answers_while_an_extension_decides() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let answered = runtime.block_on(async {
        let fx = with(|root| {
            dec(root);
            child(root);
        })
        .await;
        fx.daemon.agents.start_for_test("1", None).unwrap();
        running(&fx).await;
        live(&fx).await;
        switch(&fx, "permissionAdvice", true);
        let reply = tokio::spawn(permission_prompt(std::sync::Arc::clone(&fx.daemon)));
        let reply = tokio::time::timeout(Duration::from_secs(5), reply).await;
        std::mem::forget(fx);
        reply
    });
    runtime.shutdown_background();
    let reply = answered.expect("agent.signal answers within 5 s").unwrap();
    assert!(reply.get("error").is_none(), "{reply}");
}
