use serde_json::Value;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

pub const REAL_BOUND: Duration = Duration::from_secs(120);

pub const KEY: &str = "sk-mock-key-000000000000000000000001";

pub const SHARED: [&str; 3] = ["stop_judge", "placement", "note"];

pub struct Model {
    child: Child,
    pub url: String,
}

pub fn package_bin(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../node_modules/.bin")
        .join(name)
}

impl Model {
    pub fn start(fixture: &str) -> Self {
        Self::start_at(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/e2e/fixtures")
                .join(format!("{fixture}.json")),
        )
    }

    pub fn start_at(fixture: &Path) -> Self {
        let mut command = Command::new(package_bin("llmock"));
        command
            .env("AIMOCK_API_KEYS", KEY)
            .args(["--port", "0", "--host", "127.0.0.1"])
            .args([
                "--strict",
                "--validate-on-load",
                "--strict-tool-arguments",
                "--journal-max",
                "0",
                "--log-level",
                "info",
            ]);
        command.arg("--fixtures").arg(fixture);
        for shared in SHARED {
            command.arg("--fixtures").arg(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../rup/tests/e2e/fixtures/shared")
                    .join(format!("{shared}.json")),
            );
        }
        let mut child = command
            .stdout(Stdio::piped())
            .spawn()
            .expect("pinned aimock starts after pnpm install");
        let lines = BufReader::new(child.stdout.take().unwrap());
        let (listening, url) = std::sync::mpsc::channel();
        agents::lane::thread("aimock-listen", move || {
            for line in lines.lines().map_while(Result::ok) {
                if let Some((_, url)) = line.split_once("listening on ") {
                    let _ = listening.send(url.to_owned());
                }
            }
        });
        let url = url
            .recv_timeout(Duration::from_secs(10))
            .expect("aimock listens within its startup deadline");
        Self { child, url }
    }

    fn get(&self, resource: &str) -> Option<Value> {
        let output = Command::new("curl")
            .args(["-sf", "--max-time", "2", "--noproxy", "*", "-H"])
            .arg(format!("x-api-key: {KEY}"))
            .arg(format!("{}/__aimock/{resource}", self.url))
            .output()
            .unwrap();
        output
            .status
            .success()
            .then(|| serde_json::from_slice(&output.stdout).unwrap())
    }

    /// Holds every reply until `resume`, so a turn stays open for as long as the test needs.
    #[allow(dead_code)]
    pub fn pause(&self) {
        self.signal("-STOP");
    }

    #[allow(dead_code)]
    pub fn resume(&self) {
        self.signal("-CONT");
    }

    fn signal(&self, signal: &str) {
        let sent = Command::new("kill")
            .args([signal, &self.child.id().to_string()])
            .status()
            .unwrap();
        assert!(sent.success(), "kill {signal}: {sent}");
    }

    pub fn journal(&self) -> Vec<Value> {
        serde_json::from_value(self.get("journal").expect("aimock journal answers")).unwrap()
    }
}

impl Drop for Model {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Model {
    pub fn assert_matched(&self) {
        let journal = self.journal();
        assert!(!journal.is_empty(), "real Claude made no model request");
        assert_served(&journal);
    }

    pub async fn tool_result(&self, id: &str) -> Value {
        tokio::time::timeout(REAL_BOUND, async {
            loop {
                let journal = self.journal();
                assert_served(&journal);
                if let Some(result) = journal.iter().find_map(|e| {
                    e["body"]["messages"]
                        .as_array()?
                        .iter()
                        .find(|m| m["role"] == "tool" && m["tool_call_id"] == id)
                        .cloned()
                }) {
                    return result;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap_or_else(|_| {
            let journal = self.journal();
            panic!(
                "missing tool result {id}; last request aimock saw: {}",
                journal.last().map_or("none".to_owned(), request_kind)
            )
        })
    }
}

fn text_of(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter_map(|block| block["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

pub fn request_kind(entry: &Value) -> String {
    let messages = entry["body"]["messages"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let clip = |text: String, line: bool| {
        let text = if line {
            text.lines().next().unwrap_or("").to_owned()
        } else {
            text
        };
        text.chars().take(120).collect::<String>()
    };
    let system = messages
        .iter()
        .find(|m| m["role"] == "system")
        .map(|m| clip(text_of(&m["content"]), true))
        .unwrap_or_default();
    let last = messages
        .last()
        .map(|m| clip(text_of(&m["content"]), true))
        .unwrap_or_default();
    let retry = if last.starts_with("[structured-output-enforce]") {
        ", the retry of a one-shot that ended without StructuredOutput"
    } else {
        ""
    };
    format!(
        "{} {} (system \"{system}\", last message \"{last}\"{retry})",
        entry["response"]["status"],
        if entry["response"]["fixture"].is_null() {
            "unmatched"
        } else {
            "matched"
        },
    )
}

pub fn assert_served(journal: &[Value]) {
    let bad: Vec<String> = journal
        .iter()
        .filter(|e| e["response"]["fixture"].is_null() || e["response"]["status"] != 200)
        .map(request_kind)
        .collect();
    assert!(
        bad.is_empty(),
        "unmatched or failed aimock request: {}",
        bad.join("; ")
    );
}

pub fn routed_claude(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("claude-routed");
    std::fs::write(
        &path,
        format!(
            "#!/bin/sh\nexport ANTHROPIC_BASE_URL=\"$AIMOCK_URL\" CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1 DISABLE_AUTOUPDATER=1 CLAUDE_CODE_DISABLE_OFFICIAL_MARKETPLACE_AUTOINSTALL=1 CLAUDE_CODE_MAX_RETRIES=0\nexec '{}' \"$@\"\n",
            package_bin("claude").display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

pub fn configure(config: &Path, cwd: &Path) {
    use serde_json::json;
    std::fs::create_dir_all(config).unwrap();
    let settings = json!({
        "apiKeyHelper": "printf sk-mock-key-000000000000000000000001",
    });
    std::fs::write(config.join("settings.json"), settings.to_string()).unwrap();
    std::fs::create_dir_all(cwd.join(".claude")).unwrap();
    std::fs::write(
        cwd.join(".claude/settings.json"),
        json!({"permissions": {"defaultMode": "default"}}).to_string(),
    )
    .unwrap();
    let mut state = json!({
        "hasCompletedOnboarding": true,
        "theme": "dark",
        "lastOnboardingVersion": "2.1.300",
        "lastReleaseNotesSeen": "2.1.300",
        "customApiKeyResponses": {"approved": ["00000000000000000001"], "rejected": []},
        "hasSeenAutoDefaultNudge": true,
        "hasResetAutoModeOptInForDefaultOffer": true,
        "hasSeenAutoModeEntryWarning": true,
        "projects": {}
    });
    for path in [cwd.to_path_buf(), cwd.canonicalize().unwrap()] {
        state["projects"][path.to_str().unwrap()] = json!({"hasTrustDialogAccepted": true});
    }
    std::fs::write(config.join(".claude.json"), state.to_string()).unwrap();
}

pub fn launch_wrapper(dir: &Path, hold: &Path, held: &Path, log: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("claude-launch");
    let quoted = |path: &Path| serde_json::to_string(path.to_str().unwrap()).unwrap();
    std::fs::write(
        &path,
        format!(
            r#"#!/usr/bin/env python3
import json, os, sys, time
seen = {{n: os.environ[n] for n in ("ANTHROPIC_MODEL", "CLAUDE_CODE_EFFORT_LEVEL") if n in os.environ}}
with open({log}, "a") as log:
    log.write(json.dumps({{"argv": sys.argv[1:], "env": seen, "functionHooks": os.environ.get("CLAUDE_CODE_ENABLE_FUNCTION_HOOKS")}}) + "\n")
if sys.argv[1:2] == ["--settings"]:
    if not os.path.exists({hold}):
        open({held}, "w").close()
    while not os.path.exists({hold}):
        time.sleep(0.02)
claude = {claude}
os.execv(claude, [claude, *sys.argv[1:]])
"#,
            log = quoted(log),
            hold = quoted(hold),
            held = quoted(held),
            claude = quoted(&routed_claude(dir)),
        ),
    )
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}
