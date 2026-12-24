use crate::attested::{Attested, fake_claude, written};
use serde_json::{Value, json};
use std::path::PathBuf;

const MODULE: &str = r#"import { writeFileSync } from "node:fs";
export function register(on) {
  on("action", { name: "reach.try", label: "Try" }, async ($, { args }) => {
    const said = {};
    const attempt = async (name, call) => {
      try { said[name] = { ok: await call() }; } catch (error) { said[name] = { code: error.code, message: error.message }; }
    };
    const { project } = await $.daemon.ping();
    await attempt("spawn", () => $.agents.spawn({ cwd: project, prompt: "p", name: "Reached" }));
    await attempt("tree", () => $.rail.tree());
    await attempt("note", () => $.messages.send({ to: said.spawn.ok?.id ?? "1", kind: "note", body: "SHOP-1 is yours" }));
    await attempt("question", () => $.messages.send({ to: said.spawn.ok?.id ?? "1", kind: "question", body: "which?" }));
    await attempt("user", () => $.messages.send({ to: "you", kind: "note", body: "look here" }));
    await attempt("remove", () => $.rail.remove({ id: said.spawn.ok?.id ?? "1" }));
    writeFileSync(new URL("said.json", import.meta.url), JSON.stringify(said));
  });
}
"#;

struct Fx {
    daemon: Attested,
    said: PathBuf,
    _root: tempfile::TempDir,
}

async fn tried_with(permissions: &[&str]) -> (Fx, Value) {
    let root = tempfile::tempdir().unwrap();
    let base = root.path().canonicalize().unwrap();
    let dir = base.join("home/.roundup/extensions/reach");
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({"name": "reach", "module": "index.mjs", "permissions": permissions});
    std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.join("index.mjs"), MODULE).unwrap();
    let daemon = Attested::start(&base, "proj", |command| fake_claude(command, &base));
    daemon.set_on("reach", true).await;
    daemon.run("reach.try").await;
    let fx = Fx {
        daemon,
        said: dir.join("said.json"),
        _root: root,
    };
    let said = written(&fx.said, Value::is_object).await;
    (fx, said)
}

#[tokio::test]
async fn jr30_an_extension_with_agents_reads_the_rail_and_notes_an_agent() {
    let (fx, said) = tried_with(&["agents"]).await;
    let id = &said["spawn"]["ok"]["id"];
    assert!(id.is_string(), "{said}");
    let nodes = said["tree"]["ok"].as_array();
    assert!(
        nodes.is_some_and(|nodes| nodes.iter().any(|node| &node["id"] == id)),
        "{said}"
    );
    assert_eq!(&said["note"]["ok"]["to"], id, "{said}");
    let sent = fx
        .daemon
        .user()
        .await
        .request("message.list", json!({ "to": id }))
        .await
        .unwrap();
    let notes: Vec<_> = sent
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| message["from"]["id"] == "ext:reach")
        .map(|message| message["body"].as_str().unwrap())
        .collect();
    assert_eq!(notes, ["SHOP-1 is yours"]);
    for refused in ["question", "user"] {
        let message = said[refused]["message"].as_str().unwrap_or_default();
        assert!(message.contains("not customisable"), "{refused}: {said}");
    }
    assert!(said["remove"]["message"].is_string(), "{said}");
}

#[tokio::test]
async fn jr30_an_extension_without_agents_is_refused_the_same_calls() {
    let (_fx, said) = tried_with(&["todos"]).await;
    for refused in ["tree", "note"] {
        let message = said[refused]["message"].as_str().unwrap_or_default();
        assert!(message.contains("permission `agents`"), "{refused}: {said}");
    }
}
