use std::path::Path;
use std::time::Duration;

use agents::claude_code::{Point, Provider};
use contracts::extension::{DecideVerdict, LastAnswer, SetOnParams, SetSettingParams};
use contracts::extension_install::SetSecretParams;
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
        "settings": [setting("stopJudge"), setting("placement"), setting("startScreen")],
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

async fn turned_on(fx: &Fx) {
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
}

fn save(fx: &Fx, name: &str, value: Value) {
    fx.daemon
        .extensions
        .set_setting(
            &fx.daemon,
            SetSettingParams {
                dir: "dec".into(),
                name: name.into(),
                value,
            },
        )
        .unwrap();
}

async fn running(fx: &Fx) {
    turned_on(fx).await;
    for name in ["stopJudge", "placement", "startScreen"] {
        save(fx, name, json!(true));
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

const SEEN: &str = r#"
import { appendFileSync } from "node:fs";
export function register(on) {
  on("decide", async ($) => {
    const { model } = await $.settings.get();
    const key = process.env.ROUNDUP_SECRET_KEY ?? null;
    appendFileSync(new URL("seen.log", import.meta.url), JSON.stringify({ pid: process.pid, key, model }) + "\n");
    return [{ kind: "yesNo", id: "asks", yes: 0.9, confidence: 0.95 }];
  });
}
"#;

fn on_by_default(root: &Path) {
    dec(root);
    let dir = extensions(root).join("dec");
    let manifest = json!({
        "name": "dec", "module": "index.mjs", "permissions": [], "uses": ["decide"],
        "settings": [
            {"name": "stopJudge", "label": "Stop judge", "type": "bool", "default": true},
            {"name": "key", "label": "Key", "type": "secret", "default": ""},
            {"name": "model", "label": "Model", "type": "text", "default": "first"},
        ],
    });
    std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.join("index.mjs"), SEEN).unwrap();
}

fn seen(fx: &Fx) -> Value {
    let log = std::fs::read_to_string(extensions(fx.root.path()).join("dec/seen.log")).unwrap();
    serde_json::from_str(log.lines().last().unwrap()).unwrap()
}

fn last_answer(fx: &Fx) -> Option<LastAnswer> {
    let page = fx.daemon.extensions.settings(&fx.daemon, "dec").unwrap();
    page.last_answer
}

#[tokio::test]
async fn ed21_an_unsaved_switch_does_what_settings_shows() {
    let fx = with(on_by_default).await;
    turned_on(&fx).await;
    live(&fx).await;
    let host = &fx.daemon.extensions;
    let shown = || {
        let page = host.settings(&fx.daemon, "dec").unwrap();
        let row = page
            .settings
            .iter()
            .find(|row| row.decl.name == "stopJudge");
        row.unwrap().value.clone()
    };
    assert_eq!(shown(), json!(true));
    assert_eq!(
        host.setting_values(&fx.daemon, "dec").unwrap()["stopJudge"],
        json!(true)
    );
    ask(&fx, Point::StopJudge, "go").await.unwrap();
    save(&fx, "stopJudge", json!(false));
    assert_eq!(shown(), json!(false));
    assert!(ask(&fx, Point::StopJudge, "go").await.is_err());
}

#[tokio::test]
async fn ed22_a_saved_key_restarts_the_process_and_a_saved_setting_reaches_the_next_answer() {
    let fx = with(on_by_default).await;
    turned_on(&fx).await;
    live(&fx).await;
    ask(&fx, Point::StopJudge, "go").await.unwrap();
    let before = seen(&fx);
    assert_eq!(before["key"], Value::Null);

    let key = SetSecretParams {
        dir: "dec".into(),
        name: "key".into(),
        value: "sk-one".into(),
        header: None,
    };
    let restarted = fx.daemon.extensions.set_secret(&key).unwrap();
    restarted.await.unwrap();
    ask(&fx, Point::StopJudge, "go").await.unwrap();
    let keyed = seen(&fx);
    assert_eq!(keyed["key"], "sk-one");
    assert_ne!(keyed["pid"], before["pid"]);

    save(&fx, "model", json!("second"));
    ask(&fx, Point::StopJudge, "go").await.unwrap();
    let set = seen(&fx);
    assert_eq!(set["model"], "second");
    assert_eq!(set["pid"], keyed["pid"]);
}

#[tokio::test]
async fn ed23_settings_holds_the_last_answer_or_the_last_error() {
    let mut fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    assert_eq!(last_answer(&fx), Some(LastAnswer::Unasked));
    while fx.events.try_recv().is_ok() {}

    ask(&fx, Point::StopJudge, "go").await.unwrap();
    let Some(LastAnswer::Answered {
        at, point, verdict, ..
    }) = last_answer(&fx)
    else {
        panic!("{:?}", last_answer(&fx));
    };
    assert!(at > 0);
    assert_eq!(
        (point.as_str(), verdict),
        ("stopJudge", DecideVerdict::Asks)
    );
    let mut told = 0;
    while let Ok(event) = fx.events.try_recv() {
        told += usize::from(matches!(
            event.data,
            contracts::EventData::ExtensionAnswered
        ));
    }
    assert_eq!(told, 1);

    ask(&fx, Point::StopJudge, "throw").await.unwrap_err();
    let Some(LastAnswer::Failed { cause, .. }) = last_answer(&fx) else {
        panic!("{:?}", last_answer(&fx));
    };
    assert!(cause.contains("boom"), "{cause}");

    let off = SetOnParams {
        dir: "dec".into(),
        on: false,
    };
    fx.daemon.extensions.set_on(&off).unwrap().await.unwrap();
    assert_eq!(last_answer(&fx), None);
}
