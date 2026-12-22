use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use agents::claude_code::{Point, Provider};
use contracts::extension::{SetOnParams, SetSettingParams};
use contracts::extension_install::SetSecretParams;
use serde_json::{Value, json};

use super::{Fx, extensions, with};
use crate::extensions::decide::Decides;

const KEYED: &str = r#"
import { writeFileSync } from "node:fs";
export function register(on) {
  on("decide", async ($) => {
    const key = await $.settings.secret({ name: "key" });
    const other = await $.settings.secret({ name: "stopJudge" }).catch((error) => error.message);
    const env = Object.keys(process.env).filter((name) => name.startsWith("ROUNDUP_SECRET"));
    writeFileSync(new URL("got.json", import.meta.url), JSON.stringify({ key, other, env }));
    return [{ kind: "yesNo", id: "asks", yes: 0.9, confidence: 0.95 }];
  });
}
"#;

fn keyed(root: &Path, version: &str) {
    let dir = extensions(root).join("keyed");
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({
        "name": "keyed", "module": "index.mjs", "permissions": [], "uses": ["decide"],
        "version": version,
        "settings": [
            {"name": "stopJudge", "label": "Stop judge", "type": "bool", "default": false},
            {"name": "key", "label": "Key", "type": "secret", "default": ""},
            {"name": "headers", "label": "Headers", "type": "headers", "default": {}},
        ],
    });
    std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.join("index.mjs"), KEYED).unwrap();
}

async fn started(fx: &Fx) {
    let on = SetOnParams {
        dir: "keyed".into(),
        on: true,
    };
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..200 {
        tick.tick().await;
        if let Ok(loading) = fx.daemon.extensions.set_on(&on) {
            loading.await.unwrap();
            assert!(fx.daemon.extensions.is_live("ext:keyed"));
            return;
        }
    }
    panic!("keyed never loaded");
}

async fn save(fx: &Fx, name: &str, value: &str, header: Option<&str>) {
    let restarted = fx
        .daemon
        .extensions
        .set_secret(&SetSecretParams {
            dir: "keyed".into(),
            name: name.into(),
            value: value.into(),
            header: header.map(str::to_owned),
        })
        .unwrap();
    restarted.await.unwrap();
}

async fn judge(fx: &Fx) -> Value {
    fx.daemon
        .extensions
        .set_setting(
            &fx.daemon,
            SetSettingParams {
                dir: "keyed".into(),
                name: "stopJudge".into(),
                value: json!(true),
            },
        )
        .unwrap();
    Decides(Arc::downgrade(&fx.daemon))
        .answer(
            Point::StopJudge,
            "",
            "",
            b"Shall I?",
            Duration::from_secs(5),
        )
        .await
        .unwrap();
    let got = extensions(fx.root.path()).join("keyed/got.json");
    serde_json::from_str(&std::fs::read_to_string(got).unwrap()).unwrap()
}

#[tokio::test]
async fn xm25_a_start_an_update_and_the_settings_page_read_no_secret() {
    let fx = with(|root| keyed(root, "1.0.0")).await;
    started(&fx).await;
    save(&fx, "key", "test-key", None).await;
    save(&fx, "headers", "test-value", Some("X-Team")).await;
    fx.secrets.reads.lock().clear();

    started(&fx).await;
    keyed(fx.root.path(), "2.0.0");
    fx.daemon.extensions.scan(&fx.daemon).await;
    let host = &fx.daemon.extensions;
    assert_eq!(host.list(&fx.daemon)[0].version.as_deref(), Some("2.0.0"));
    let page = host.settings(&fx.daemon, "keyed").unwrap();
    assert_eq!(page.settings[1].value, "set");
    assert_eq!(page.settings[2].value, json!({"X-Team": "set"}));
    assert_eq!(*fx.secrets.reads.lock(), Vec::<String>::new());
}

#[tokio::test]
async fn xm25_the_feature_reads_the_secret_it_asks_for_when_it_runs() {
    let fx = with(|root| keyed(root, "1.0.0")).await;
    started(&fx).await;
    let got = judge(&fx).await;
    assert_eq!(got["key"], Value::Null);
    assert_eq!(got["env"], json!([]));
    assert!(got["other"].as_str().unwrap().contains("secret setting"));

    save(&fx, "key", "test-key", None).await;
    fx.secrets.reads.lock().clear();
    assert_eq!(judge(&fx).await["key"], "test-key");
    assert_eq!(*fx.secrets.reads.lock(), ["keyed/key"]);
}
