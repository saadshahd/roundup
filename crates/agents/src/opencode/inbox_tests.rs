use super::*;

#[test]
fn op4_the_plugin_sends_each_message_under_one_id_and_never_echoes_it() {
    if std::process::Command::new("node")
        .arg("--version")
        .output()
        .is_err()
    {
        println!("skipped: node is not on PATH");
        return;
    }
    let fx = fixture();
    let signals = fx.data.join("signals.txt");
    std::fs::write(
        &fx.rup,
        format!(
            "#!/bin/sh\ncat >> {}\necho >> {}\n",
            signals.display(),
            signals.display()
        ),
    )
    .unwrap();
    launch_with(fx.var(), &fx.request()).unwrap();
    let socket =
        super::inbox_socket(fx.var(), &fx.data, crate::id::AgentId::parse("7").unwrap()).unwrap();
    let plugin = fx.data.join("agents/7.opencode/index.js");
    let driver = format!(
        r#"import {{ connect }} from "node:net";
const plugin = (await import({plugin:?})).default;
const sent = [];
const hooks = {{}};
plugin.setup({{
  session: {{
    hook: (name, fn) => {{ hooks[name] = fn; }},
    prompt: async (input) => {{ sent.push(input); return {{ id: input.id }}; }},
    switchModel: async () => {{}},
  }},
}});
const hand = (request) => new Promise((resolve, reject) => {{
  const socket = connect({socket:?}, () => socket.write(JSON.stringify(request) + "\n"));
  let reply = "";
  socket.on("data", (chunk) => {{ reply += chunk; }});
  socket.on("end", () => resolve(JSON.parse(reply)));
  socket.on("error", reject);
}});
let first;
for (let tries = 0; !first && tries < 100; tries++) {{
  first = await hand({{ id: 12, text: "hi", session: "ses_rail" }}).catch(() => new Promise((r) => setTimeout(r, 20)));
}}
const again = await hand({{ id: 12, text: "hi", session: "ses_rail" }});
await hooks.prompt({{ sessionID: "ses_seen", messageID: again.id, prompt: {{ text: "hi" }} }});
await hooks.prompt({{ sessionID: "ses_seen", messageID: "msg_user", prompt: {{ text: "typed" }} }});
const later = await hand({{ id: 13, text: "later", session: "ses_rail" }});
const bad = await hand({{ id: "x", text: "hi" }});
console.log(JSON.stringify({{ first, again, later, bad, sent }}));
process.exit(0);
"#,
        plugin = plugin.to_str().unwrap(),
        socket = socket.to_str().unwrap(),
    );
    let out = std::process::Command::new("node")
        .args(["--input-type=module", "-e", &driver])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let got: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        got["first"],
        serde_json::json!({"ok": true, "id": "msg_rup_rail_12"})
    );
    assert_eq!(got["again"], got["first"]);
    assert_eq!(
        got["later"],
        serde_json::json!({"ok": true, "id": "msg_rup_seen_13"})
    );
    assert_eq!(got["bad"]["ok"], serde_json::json!(false));
    let sent = got["sent"].as_array().unwrap();
    assert_eq!(sent.len(), 3);
    assert_eq!(
        sent[0],
        serde_json::json!({"sessionID": "ses_rail", "id": "msg_rup_rail_12", "text": "hi", "delivery": "queue"})
    );
    assert_eq!(sent[1], sent[0]);
    let signalled = std::fs::read_to_string(&signals).unwrap_or_default();
    assert!(signalled.contains("\"typed\""), "{signalled}");
    assert!(!signalled.contains("\"hi\""), "{signalled}");
    assert_eq!(
        std::fs::metadata(&socket).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[test]
fn op3_a_symlinked_socket_folder_still_launches_with_typing_only() {
    let fx = fixture();
    let elsewhere = fx.data.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let socket =
        super::inbox_socket(fx.var(), &fx.data, crate::id::AgentId::parse("7").unwrap()).unwrap();
    std::os::unix::fs::symlink(&elsewhere, socket.parent().unwrap()).unwrap();
    launch_with(fx.var(), &fx.request()).unwrap();
    let plugin = std::fs::read_to_string(fx.data.join("agents/7.opencode/index.js")).unwrap();
    assert!(plugin.contains("const SOCKET = null;"), "{plugin}");
}

#[test]
fn a5482e_the_plugin_tells_a_sessions_last_answer_once_when_it_rests() {
    let fx = fixture();
    let signals = fx.data.join("signals.txt");
    std::fs::write(
        &fx.rup,
        format!(
            "#!/bin/sh\ncat >> {}\necho >> {}\n",
            signals.display(),
            signals.display()
        ),
    )
    .unwrap();
    launch_with(fx.var(), &fx.request()).unwrap();
    let plugin = fx.data.join("agents/7.opencode/index.js");
    let source = std::fs::read_to_string(&plugin).unwrap();
    assert!(source.contains("signal({ type: \"session.idle\", sessionID, text }, 60);"));
    let driver = format!(
        r#"const {{ default: plugin, RoundupSignal }} = await import({plugin:?});
const answer = (id) => ({{ id, type: "assistant", content: [{{ type: "text", text: `answer ${{id}}` }}] }});
const asked = {{ id: "u", type: "user", text: "go on" }};
let messages = [asked, answer("a1")];
const hooks = {{}};
plugin.setup({{
  session: {{
    hook: (name, fn) => {{ hooks[name] = fn; }},
    get: async ({{ sessionID }}) => ({{ parentID: sessionID === "ses_sub" ? "ses_1" : undefined }}),
    context: async () => messages,
  }},
}});
const idle = (sessionID) => hooks["experimental.idle"]({{ sessionID }});
await idle("ses_sub");
await idle("ses_1");
await idle("ses_1");
messages = [asked, answer("a1"), asked];
await idle("ses_1");
const old = await RoundupSignal({{ client: {{ session: {{
  get: async () => ({{ data: {{}} }}),
  messages: async () => ({{ data: [{{ info: {{ id: "b1", role: "assistant" }}, parts: [{{ type: "text", text: "answer b1" }}] }}] }}),
}} }} }});
await old.event({{ event: {{ type: "session.idle", properties: {{ sessionID: "ses_1" }} }} }});
process.exit(0);
"#,
        plugin = plugin.to_str().unwrap(),
    );
    let out = std::process::Command::new("node")
        .args(["--input-type=module", "-e", &driver])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let told: Vec<serde_json::Value> = std::fs::read_to_string(&signals)
        .unwrap()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .filter(|signal: &serde_json::Value| signal["type"] == "session.idle")
        .collect();
    let told: Vec<_> = told.iter().map(|each| each["text"].as_str()).collect();
    assert_eq!(told, [Some("answer a1"), Some("answer b1")]);
}
