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
    if (frame.state === "hang") return new Promise(() => {});
    if (frame.state === "nokey") throw Object.assign(new Error("Add key: set TYPESAFE_API_KEY"), { fixable: true });
    if (frame.state === "words") throw Object.assign(new Error("anything at all"), { fixable: true });
    if (frame.state === "vendor") throw new Error("Add key: decided d1 : use a model");
    if (frame.state === "mistyped") return [{ kind: "score", id: "asks", score: 1, confidence: 1 }];
    if (frame.state === "weight") return [{ ...yes, weight: 9 }];
    if (frame.point === "placement") return frame.questions.map((q) => q.kind === "choice"
      ? { kind: "choice", id: q.id, probabilities: { [q.options[0]]: 0.9 }, confidence: 0.9 }
      : { kind: "yesNo", id: q.id, yes: 0.95, confidence: 0.95 });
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

async fn turned_on(fx: &Fx, dir: &str) {
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let on = SetOnParams {
        dir: dir.into(),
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

fn setting(name: &str, value: Value) -> SetSettingParams {
    SetSettingParams {
        dir: "dec".into(),
        name: name.into(),
        value,
    }
}

fn save(fx: &Fx, name: &str, value: Value) {
    fx.daemon
        .extensions
        .set_setting(&fx.daemon, setting(name, value))
        .unwrap();
}

async fn running(fx: &Fx) {
    turned_on(fx, "dec").await;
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
    let answer = ask(&fx, Point::StopJudge, "nokey").await;
    assert!(answer.unwrap_err().contains("Add key:"));
    let problems = fx.problems();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(problems[0].0, "dec");
    assert!(ask(&fx, Point::StopJudge, "again").await.is_ok());
}

#[tokio::test]
async fn xm30_a_timed_out_answer_raises_no_problem_and_logs_one_line() {
    let mut fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    fx.problems();
    let answer = ask(&fx, Point::StopJudge, "hang").await;
    assert!(answer.unwrap_err().contains("no answer in"));
    assert!(fx.problems().is_empty());
    let log = std::fs::read_to_string(fx.root.path().join("data/decide.log")).unwrap();
    assert_eq!(log.lines().count(), 1, "{log}");
    assert!(log.contains("stopJudge") && log.contains("late"), "{log}");
    assert!(ask(&fx, Point::StopJudge, "throw").await.is_err());
    assert!(fx.problems().is_empty());
    let log = std::fs::read_to_string(fx.root.path().join("data/decide.log")).unwrap();
    assert_eq!(log.lines().count(), 2, "{log}");
}

fn dec_shadow(root: &Path) {
    dec(root);
    let dir = extensions(root).join("dec");
    let mut manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("rup-extension.json")).unwrap())
            .unwrap();
    manifest["settings"].as_array_mut().unwrap().push(
        json!({"name": "stopJudgeShadow", "label": "shadow", "type": "bool", "default": false}),
    );
    std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
}

#[tokio::test]
async fn xm32_the_daemon_writes_no_line_for_a_shadow_point() {
    let fx = with(dec_shadow).await;
    turned_on(&fx, "dec").await;
    save(&fx, "stopJudgeShadow", json!(true));
    live(&fx).await;
    let answer = ask(&fx, Point::StopJudge, "hang").await;
    assert!(answer.unwrap_err().contains("no answer in"));
    assert!(!fx.root.path().join("data/decide.log").exists());
}

#[tokio::test]
async fn xm30_a_missing_key_still_raises_its_problem() {
    let mut fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    fx.problems();
    ask(&fx, Point::StopJudge, "nokey").await.unwrap_err();
    assert_eq!(fx.problems().len(), 1);
    assert!(!fx.root.path().join("data/decide.log").exists());
}

#[tokio::test]
async fn xm31_a_fixable_error_raises_its_problem_whatever_its_words() {
    let mut fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    fx.problems();
    ask(&fx, Point::StopJudge, "words").await.unwrap_err();
    assert_eq!(fx.problems().len(), 1);
}

#[tokio::test]
async fn xm31_an_unfixable_error_holding_decided_or_add_key_raises_no_problem() {
    let mut fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    fx.problems();
    ask(&fx, Point::StopJudge, "vendor").await.unwrap_err();
    assert!(fx.problems().is_empty());
    let log = std::fs::read_to_string(fx.root.path().join("data/decide.log")).unwrap();
    assert!(log.contains("Add key:"), "{log}");
}

#[tokio::test]
async fn xm31_a_rejected_answer_frame_still_raises_one_problem() {
    let mut fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    fx.problems();
    ask(&fx, Point::StopJudge, "mistyped").await.unwrap_err();
    assert_eq!(fx.problems().len(), 1);
}

#[tokio::test]
async fn xm30_a_timed_out_answer_still_shows_as_the_last_error() {
    let fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    ask(&fx, Point::StopJudge, "hang").await.unwrap_err();
    let Some(LastAnswer::Failed { cause, .. }) = last_answer(&fx) else {
        panic!("{:?}", last_answer(&fx));
    };
    assert!(cause.contains("no answer in"), "{cause}");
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
    assert!(ask(&fx, Point::StartScreen, "x").await.is_err());
    assert!(frames(&fx).is_empty());
}

#[tokio::test]
async fn a10181a_a_placement_frame_holds_a_choice_and_a_yes_no_per_span() {
    let fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    let options = json!([
        {"n": 1, "id": "w1", "name": "one", "title": null, "status": null},
        {"n": 2, "id": "w2", "name": "two", "title": null, "status": null},
    ]);
    let input = json!({"questions": [
        {"id": "span0", "text": "fix it", "choice": options, "yesno": "Fits?"},
        {"id": "span1", "text": "add it", "choice": options, "yesno": "Fits?"},
    ]});
    let answer = ask(&fx, Point::Placement, &input.to_string())
        .await
        .unwrap();
    let frames = frames(&fx);
    assert_eq!(frames.len(), 1);
    let kinds: Vec<_> = frames[0]["questions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|q| q["kind"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(kinds, ["choice", "yesNo", "choice", "yesNo"]);
    assert_eq!(frames[0]["questions"][0]["options"], json!(["w1", "w2"]));
    let first = &answer["answers"][0];
    assert_eq!(first["id"], "span0");
    assert_eq!(first["confidence"], 0.95);
    assert_eq!(first["probabilities"], json!([0.9, 0.0]));
    assert_eq!(answer["answers"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn a10181c_a_placement_switch_off_sends_no_frame() {
    let fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    switch(&fx, "placement", false);
    assert!(
        ask(&fx, Point::Placement, r#"{"questions":[]}"#)
            .await
            .is_err()
    );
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
    fx.daemon
        .extensions
        .rescan(std::sync::Arc::clone(&fx.daemon), "dec")
        .await
        .unwrap();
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

const SEEN: &str = r#"
import { appendFileSync } from "node:fs";
export function register(on) {
  on("decide", async ($) => {
    const { model } = await $.settings.get();
    const key = await $.settings.secret({ name: "key" });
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

fn twins(root: &Path) {
    on_by_default(root);
    let (dec, twin) = (extensions(root).join("dec"), extensions(root).join("twin"));
    std::fs::create_dir_all(&twin).unwrap();
    std::fs::copy(dec.join("index.mjs"), twin.join("index.mjs")).unwrap();
    let manifest = std::fs::read_to_string(dec.join("rup-extension.json")).unwrap();
    let manifest = manifest.replace(r#""name":"dec""#, r#""name":"twin""#);
    std::fs::write(twin.join("rup-extension.json"), manifest).unwrap();
}

async fn defaults() -> Fx {
    let fx = with(on_by_default).await;
    turned_on(&fx, "dec").await;
    live(&fx).await;
    fx
}

fn keyed(fx: &Fx, value: &str) {
    let key = SetSecretParams {
        dir: "dec".into(),
        name: "key".into(),
        value: value.into(),
        header: None,
    };
    fx.daemon.extensions.set_secret(&key).unwrap();
}

async fn seen_next(fx: &Fx) -> Value {
    ask(fx, Point::StopJudge, "go").await.unwrap();
    seen(fx)
}

fn shown(fx: &Fx, name: &str) -> Value {
    let page = fx.daemon.extensions.settings(&fx.daemon, "dec").unwrap();
    let row = page.settings.iter().find(|row| row.decl.name == name);
    row.unwrap().value.clone()
}

#[tokio::test]
async fn xm22_an_unsaved_bool_reads_its_manifest_default_on_the_decide_toggles() {
    let fx = defaults().await;
    ask(&fx, Point::StopJudge, "go").await.unwrap();
}

#[tokio::test]
async fn xm22_a_saved_false_overrides_a_default_true() {
    let fx = defaults().await;
    save(&fx, "stopJudge", json!(false));
    assert_eq!(shown(&fx, "stopJudge"), json!(false));
    assert!(ask(&fx, Point::StopJudge, "go").await.is_err());
}

#[tokio::test]
async fn xm22_the_settings_page_and_the_daemon_read_one_value() {
    let fx = defaults().await;
    let read = || fx.daemon.extensions.setting_values(&fx.daemon, "dec");
    assert_eq!(shown(&fx, "stopJudge"), json!(true));
    assert_eq!(read().unwrap()["stopJudge"], json!(true));
    assert_eq!(seen_next(&fx).await["model"], shown(&fx, "model"));
    save(&fx, "stopJudge", json!(false));
    assert_eq!(read().unwrap()["stopJudge"], shown(&fx, "stopJudge"));
}

#[tokio::test]
async fn xm23_a_saved_secret_is_read_without_a_restart() {
    let fx = defaults().await;
    let before = seen_next(&fx).await;
    assert_eq!(before["key"], Value::Null);
    keyed(&fx, "sk-one");
    let after = seen_next(&fx).await;
    assert_eq!(after["key"], "sk-one");
    assert_eq!(after["pid"], before["pid"]);
}

#[tokio::test]
async fn xm23_a_removed_secret_is_gone_without_a_restart() {
    let fx = defaults().await;
    keyed(&fx, "sk-one");
    let before = seen_next(&fx).await;
    assert_eq!(before["key"], "sk-one");
    keyed(&fx, "");
    let after = seen_next(&fx).await;
    assert_eq!(after["key"], Value::Null);
    assert_eq!(after["pid"], before["pid"]);
}

#[tokio::test]
async fn xm23_saving_a_setting_restarts_that_extension_only() {
    let fx = with(twins).await;
    turned_on(&fx, "dec").await;
    turned_on(&fx, "twin").await;
    let host = &fx.daemon.extensions;
    let child = |dir: &str| host.state.lock().loaded[dir].live.clone().unwrap();
    let (dec, twin) = (child("dec"), child("twin"));
    let restarted = host
        .save_setting(&fx.daemon, setting("model", json!("second")))
        .unwrap();
    restarted.await.unwrap();
    assert!(!std::sync::Arc::ptr_eq(&dec, &child("dec")));
    assert!(std::sync::Arc::ptr_eq(&twin, &child("twin")));
    assert_eq!(seen_next(&fx).await["model"], "second");
}

#[tokio::test]
async fn xm24_a_decided_answer_shows_time_point_verdict_and_latency() {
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
}

#[tokio::test]
async fn xm24_a_newer_error_shows_its_cause_in_place_of_the_answer() {
    let fx = with(dec).await;
    running(&fx).await;
    live(&fx).await;
    ask(&fx, Point::StopJudge, "go").await.unwrap();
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
