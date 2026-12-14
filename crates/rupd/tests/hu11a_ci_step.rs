#![allow(clippy::print_stderr)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use contracts::agent::{RailNode, SignalParams};
use rpc::Client;
use serde_json::{Value, json};

const BOUND: Duration = Duration::from_secs(40);
const TITLE: &str = "Mend the sprocket-4471";
const BODY: &str = "Body words quokka-9902";
const TOKEN: &str = "ci-token-5513";
const RUN_ID: &str = "run-4242";

fn git(dir: &Path, args: &[&str]) {
    let done = Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "protocol.file.allow=always",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(done.status.success(), "git {args:?}: {done:?}");
}

const FIXTURE: &str = r#"import { writeFileSync } from "node:fs";
const at = (file) => new URL(file, import.meta.url);
export function register(on) {
  on("action", { name: "ci.step", label: "Step" }, async ($, { args }) => {
    const todo = await $.todos.get({ id: args.todo.id });
    const thread = await $.todos.comments({ id: args.todo.id });
    const pad = await $.pads.read({ name: args.pads[0].name });
    writeFileSync(at("seen.json"), JSON.stringify({ args, todo, pad, thread }));
    await $.agents.spawn({
      cwd: args.project,
      prompt: "Do the step",
    });
  });
}
"#;

fn sidecar() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../packages/sidecar")
        .canonicalize()
        .unwrap()
}

fn transcript(cwd: &Path, text: &str) -> String {
    format!(
        "{}\n",
        json!({
            "type": "user", "uuid": "00000000-0000-4000-8000-0000000000a1", "sessionId": SESSION,
            "cwd": cwd, "timestamp": "2026-11-28T10:00:00.000Z",
            "message": { "role": "user", "content": text },
        })
    )
}

struct Run {
    root: tempfile::TempDir,
    runner: PathBuf,
    child: Child,
}

impl Run {
    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn seen(&self) -> Option<Value> {
        let text =
            std::fs::read_to_string(self.path("tmp/roundup/extensions/fixture/seen.json")).ok()?;
        serde_json::from_str(&text).ok()
    }

    fn socket(&self) -> PathBuf {
        self.path("rupd.sock")
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if std::thread::panicking() {
            use std::io::Read;
            let mut log = String::new();
            if let Some(mut pipe) = self.child.stderr.take() {
                let _ = pipe.read_to_string(&mut log);
            }
            eprintln!("rupd --ci stderr:\n{log}");
        }
    }
}

fn start(stop: bool, token: bool) -> Run {
    start_with(stop, token, None, false, None)
}

const SESSION: &str = "00000000-0000-4000-8000-000000000036";

fn start_with(
    stop: bool,
    token: bool,
    resume_of: Option<&str>,
    real_sidecar: bool,
    script: Option<&str>,
) -> Run {
    let root = tempfile::tempdir().unwrap();
    let base = root.path().canonicalize().unwrap();
    let ext = base.join("tmp/roundup/extensions/fixture");
    std::fs::create_dir_all(&ext).unwrap();
    std::fs::write(
        ext.join("rup-extension.json"),
        json!({ "name": "fixture", "module": "index.mjs", "permissions": ["agents", "todos", "pads"] })
            .to_string(),
    )
    .unwrap();
    std::fs::write(ext.join("index.mjs"), FIXTURE).unwrap();
    let decoy = base.join("tmp/roundup/extensions/decoy");
    std::fs::create_dir_all(&decoy).unwrap();
    std::fs::write(
        decoy.join("rup-extension.json"),
        json!({ "name": "decoy", "module": "index.mjs", "permissions": [] }).to_string(),
    )
    .unwrap();
    std::fs::write(
        decoy.join("index.mjs"),
        "import { writeFileSync } from \"node:fs\";\nexport function register() { writeFileSync(new URL(\"loaded\", import.meta.url), \"x\"); }\n",
    )
    .unwrap();

    let origin = base.join("origin.git");
    git(&base, &["init", "--bare", "-q", origin.to_str().unwrap()]);
    let seed = base.join("seed");
    std::fs::create_dir_all(&seed).unwrap();
    git(&seed, &["init", "-q"]);
    let mut payload = json!({
        "run_key": "k1", "hold": "h1",
        "todo": { "id": 77, "title": TITLE, "body": BODY, "change": 5, "comments": [
            { "author": "you", "body": "first-thread-3318" },
            { "author": "agent-9", "body": "second-thread-3318" }
        ] },
        "pads": [{ "name": "plan", "text": "pad text", "revision": 3 }],
        "step": "build", "branch": "hum/todo-77",
        "extension": { "name": "fixture", "grants": [] },
        "settings": { "cap": 8 }, "retries": 1
    });
    if let Some(resume_of) = resume_of {
        payload["resume_of"] = json!(resume_of);
        payload["answer"] = json!("use the second approach");
    }
    std::fs::write(seed.join("payload.json"), payload.to_string()).unwrap();
    git(&seed, &["add", "."]);
    git(&seed, &["commit", "-q", "-m", "payload"]);
    git(
        &seed,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );
    git(
        &seed,
        &["push", "-q", "origin", "HEAD:refs/roundup/inbox/k1"],
    );
    if stop {
        git(
            &seed,
            &["push", "-q", "origin", "HEAD:refs/roundup/stop/h1"],
        );
    }
    if let Some(resume_of) = resume_of {
        let project = base.join("out/project");
        std::fs::write(
            seed.join(format!("{SESSION}.jsonl")),
            transcript(&project, "saved earlier"),
        )
        .unwrap();
        git(&seed, &["add", "."]);
        git(&seed, &["commit", "-q", "-m", "conversation"]);
        git(
            &seed,
            &[
                "push",
                "-q",
                "origin",
                &format!("HEAD:refs/roundup/conversations/{resume_of}/agent-1"),
            ],
        );
    }

    let runner = base.join("runner");
    std::fs::create_dir_all(&runner).unwrap();
    git(&runner, &["init", "-q"]);
    git(
        &runner,
        &["remote", "add", "origin", origin.to_str().unwrap()],
    );

    let rupd = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
    let rup = rupd.with_file_name("rup");
    assert!(rup.is_file(), "cargo build -p rup first");
    let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rup/tests/e2e/fake_claude.py");
    let wrapper = base.join("claude");
    let body = script.map_or_else(
        || {
            format!(
                "#!/bin/sh\nprintf %s \"$CLAUDE_CODE_OAUTH_TOKEN\" > {}\nprintf 'AGENT-SCREEN-8830 '\n{}exec {} \"$@\"\n",
                base.join("seen-token").display(),
                writes_conversation(&base),
                fake.display()
            )
        },
        |script| {
            let cmds = base.join("cmds");
            std::fs::create_dir_all(cmds.join(".claude/commands")).unwrap();
            std::fs::create_dir_all(cmds.join(".claude/skills")).unwrap();
            std::fs::write(
                cmds.join(".claude/commands/deploy.md"),
                "---\ndescription: Deploy it\nargument-hint: <env>\n---\nGo.\n",
            )
            .unwrap();
            let mine = base.join("home/.claude/skills/mine-7731");
            std::fs::create_dir_all(&mine).unwrap();
            std::fs::write(mine.join("SKILL.md"), "---\nname: mine-7731\n---\nMine.\n").unwrap();
            let script = script
                .replace("{FAKE}", &fake.display().to_string())
                .replace("{CONV}", &writes_conversation(&base))
                .replace("{HOLD}", &base.join("session-hold").display().to_string())
                .replace("{CMDS}", &cmds.display().to_string())
                .replace("{HANDSHAKE}", &sidecar().join("fake-claude.mjs").display().to_string());
            format!("#!/bin/sh\n{script}\n")
        },
    );
    std::fs::write(&wrapper, body).unwrap();
    std::fs::set_permissions(
        &wrapper,
        std::os::unix::fs::PermissionsExt::from_mode(0o755),
    )
    .unwrap();
    let mut command = Command::new(&rupd);
    command
        .args(["--ci", "--run", "k1", "--out"])
        .arg(base.join("out"))
        .current_dir(&runner)
        .env("HOME", base.join("home"))
        .env("RUNNER_TEMP", base.join("tmp"))
        .env("GITHUB_RUN_ID", RUN_ID)
        .env("RUPD_SOCKET", base.join("rupd.sock"))
        .env("ROUNDUP_DATA_DIR", base.join("data"))
        .env("ROUNDUP_RUP_BIN", &rup)
        .env("ROUNDUP_CLAUDE_BIN", &wrapper)
        .env(
            "ROUNDUP_SIDECAR_DIR",
            if real_sidecar {
                sidecar()
            } else {
                base.join("unused-sidecar")
            },
        )
        .env("CLAUDE_CONFIG_DIR", base.join("config"))
        .env("FAKE_CLAUDE_LAUNCH_LOG", base.join("launches"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if token {
        command.env("CLAUDE_CODE_OAUTH_TOKEN", TOKEN);
    }
    if resume_of.is_some() {
        command.env("FAKE_CLAUDE_PROMPT_LOG", base.join("prompts"));
    }
    std::fs::create_dir_all(base.join("home")).unwrap();
    let child = command.spawn().unwrap();
    Run {
        root,
        runner,
        child,
    }
}

fn writes_conversation(base: &Path) -> String {
    let record = transcript(&base.join("out/project"), "Do the step");
    format!(
        "case \" $* \" in *\" --settings \"*)\ndir=\"{config}/projects/$(pwd -P | sed 's/[^A-Za-z0-9]/-/g')\"\nmkdir -p \"$dir\"\nprintf %s '{record}' > \"$dir/{SESSION}.jsonl\";;\nesac\n",
        config = base.join("config").display(),
        record = record.replace('\'', "")
    )
}

async fn until<T>(what: &str, mut found: impl FnMut() -> Option<T>) -> T {
    let begun = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    while begun.elapsed() < BOUND {
        tick.tick().await;
        if let Some(value) = found() {
            return value;
        }
    }
    panic!("timed out waiting for {what}");
}

#[tokio::test]
async fn hu11a_ci_seeds_a_scratch_project_from_the_payload() {
    let run = start(false, true);
    let seen = until("the step to run", || run.seen()).await;
    assert_eq!(seen["todo"]["title"], TITLE);
    assert_eq!(seen["todo"]["body"], BODY);
    assert_eq!(seen["pad"]["text"], "pad text");
    let args = &seen["args"];
    assert_eq!(args["runKey"], "k1");
    assert_eq!(args["hold"], "h1");
    assert_eq!(args["step"], "build");
    assert_eq!(args["branch"], "hum/todo-77");
    assert_eq!(args["retries"], 1);
    assert_eq!(args["settings"], json!({ "cap": 8 }));
    assert_eq!(args["todo"]["change"], 5);
    assert_eq!(args["todo"]["payloadId"], 77);
    assert_eq!(args["pads"], json!([{ "name": "plan", "revision": 3 }]));
    assert!(run.runner.join(".git").is_dir());
}

#[tokio::test]
async fn hu69_a_ci_step_prompt_carries_the_thread() {
    let run = start(false, true);
    let seen = until("the step to run", || run.seen()).await;
    let bodies: Vec<&str> = seen["thread"]
        .as_array()
        .unwrap()
        .iter()
        .map(|comment| comment["body"].as_str().unwrap())
        .collect();
    assert_eq!(bodies, ["first-thread-3318", "agent-9: second-thread-3318"]);
}

#[tokio::test]
async fn hu11a_ci_loads_the_named_extension() {
    let run = start(false, true);
    until("the step to run", || run.seen()).await;
    assert!(!run.path("tmp/roundup/extensions/decoy/loaded").exists());
}

#[tokio::test]
async fn hu11a_a_stop_ref_ends_the_run_before_any_step() {
    let mut run = start(true, true);
    let status = until("the run to end", || run.child.try_wait().unwrap()).await;
    assert!(status.success(), "{status:?}");
    assert!(run.seen().is_none());
    assert!(!run.path("launches").exists());
}

#[tokio::test]
async fn hu11a_the_agent_runs_through_the_adapter_with_the_jobs_credential() {
    let run = start(false, true);
    until("the fake claude to start", || {
        run.path("launches").exists().then_some(())
    })
    .await;
    let seen = until("the credential", || {
        std::fs::read_to_string(run.path("seen-token"))
            .ok()
            .filter(|text| !text.is_empty())
    })
    .await;
    assert_eq!(seen, TOKEN);
    let launch = std::fs::read_to_string(run.path("launches")).unwrap();
    assert!(launch.contains("--settings"), "{launch}");
}

async fn agent_node(run: &Run) -> (Client, RailNode) {
    let socket = until("the socket", || {
        let socket = run.socket();
        socket.exists().then_some(socket)
    })
    .await;
    let client = Client::connect(&socket).await.unwrap();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let node = loop {
        tick.tick().await;
        let tree = client.request("rail.tree", Value::Null).await.unwrap();
        let nodes: Vec<RailNode> = serde_json::from_value(tree).unwrap();
        if let Some(node) = nodes
            .into_iter()
            .find(|node| node.attempt().is_some() && node.has_conversation())
        {
            break node;
        }
    };
    (client, node)
}

async fn needs_you(run: &Run) {
    let (client, node) = agent_node(run).await;
    client
        .request(
            "agent.signal",
            serde_json::to_value(SignalParams {
                id: node.id.clone(),
                attempt: node.attempt().unwrap(),
                payload: json!({ "hook_event_name": "PermissionRequest", "tool_name": "Bash", "tool_input": { "command": "ls" } }),
                report: None,
            })
            .unwrap(),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn hu11a_needs_you_ends_the_step_as_a_question() {
    let mut run = start(false, true);
    until("the step to run", || run.seen()).await;
    needs_you(&run).await;
    let status = until("the run to end", || run.child.try_wait().unwrap()).await;
    assert!(status.success(), "{status:?}");
    let outcome: Value =
        serde_json::from_slice(&std::fs::read(run.path("out/outcome.json")).unwrap()).unwrap();
    assert_eq!(outcome["outcome"], "question");
    assert_eq!(outcome["hold"], "h1");
    assert!(
        outcome["question"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    );
}

#[tokio::test]
async fn hu11a_the_job_log_holds_no_todo_text_or_agent_output() {
    let mut run = start(false, true);
    until("the step to run", || run.seen()).await;
    needs_you(&run).await;
    until("the run to end", || run.child.try_wait().unwrap()).await;
    let outcome = std::fs::read_to_string(run.path("out/outcome.json")).unwrap();
    let output = run.child.wait_with_output_taken();
    let log = String::from_utf8_lossy(&output.0).into_owned() + &String::from_utf8_lossy(&output.1);
    for secret in [TITLE, BODY, "pad text", "AGENT-SCREEN-8830", TOKEN, "Bash"] {
        assert!(!log.contains(secret), "{secret} in the log:\n{log}");
    }
    assert!(log.contains("k1") && log.contains("build"), "{log}");
    assert!(outcome.contains("question"));
}

trait Taken {
    fn wait_with_output_taken(&mut self) -> (Vec<u8>, Vec<u8>);
}

impl Taken for Child {
    fn wait_with_output_taken(&mut self) -> (Vec<u8>, Vec<u8>) {
        use std::io::Read;
        let (mut out, mut err) = (Vec::new(), Vec::new());
        self.stdout.take().unwrap().read_to_end(&mut out).unwrap();
        self.stderr.take().unwrap().read_to_end(&mut err).unwrap();
        (out, err)
    }
}

async fn effects_then_question(run: &mut Run) {
    let seen = until("the step to run", || run.seen()).await;
    let todo = seen["args"]["todo"]["id"].clone();
    let (client, _) = agent_node(run).await;
    client
        .request("todo.update", json!({ "id": todo, "body": "new body" }))
        .await
        .unwrap();
    client
        .request("pad.write", json!({ "name": "plan", "text": "new plan" }))
        .await
        .unwrap();
    needs_you(run).await;
    until("the run to end", || run.child.try_wait().unwrap()).await;
}

fn outbox(run: &Run) -> (String, Vec<Value>) {
    let origin = run.path("origin.git");
    let refs = Command::new("git")
        .args(["for-each-ref", "--format=%(refname)", "refs/roundup/runs/"])
        .current_dir(&origin)
        .output()
        .unwrap();
    let refs = String::from_utf8(refs.stdout).unwrap();
    let name = refs.trim().to_owned();
    assert_eq!(refs.lines().count(), 1, "{refs}");
    let shown = Command::new("git")
        .args(["show", &format!("{name}:reports.jsonl")])
        .current_dir(&origin)
        .output()
        .unwrap();
    assert!(shown.status.success(), "{shown:?}");
    let reports = String::from_utf8(shown.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    (name, reports)
}

fn types(reports: &[Value]) -> Vec<&str> {
    reports
        .iter()
        .map(|report| report["kind"]["type"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn hu11b_each_report_carries_its_hold_id_report_id_and_kind() {
    let mut run = start(false, true);
    effects_then_question(&mut run).await;
    let (name, reports) = outbox(&run);
    let lane = name.strip_prefix("refs/roundup/runs/").unwrap();
    let kinds = types(&reports);
    let at = |kind: &str| kinds.iter().position(|found| *found == kind).unwrap();
    assert!(kinds.contains(&"status"), "{kinds:?}");
    assert!(at("todo_write") < at("pad_write"), "{kinds:?}");
    assert_eq!(kinds.last(), Some(&"question"));
    assert_eq!(kinds.iter().filter(|kind| **kind == "question").count(), 1);
    for (at, report) in reports.iter().enumerate() {
        assert_eq!(report["report"], format!("{lane}:{}", at + 1));
    }
    let todo = &reports[at("todo_write")]["kind"];
    assert_eq!(
        (todo["todo"].clone(), todo["change"].clone()),
        (json!(77), json!(5))
    );
    assert_eq!(todo["body"], "new body");
    let pad = &reports[at("pad_write")]["kind"];
    assert_eq!(
        (pad["name"].clone(), pad["revision"].clone()),
        (json!("plan"), json!(3))
    );
    assert_eq!(pad["text"], "new plan");
}

#[tokio::test]
async fn hu11b_the_first_report_carries_the_run_id() {
    let mut run = start(false, true);
    effects_then_question(&mut run).await;
    let (_, reports) = outbox(&run);
    assert_eq!(reports[0]["run"], RUN_ID);
    assert!(
        reports[1..]
            .iter()
            .all(|report| report.get("run").is_none())
    );
}

#[tokio::test]
async fn hu11b_the_outbox_is_pushed_to_the_runs_ref() {
    let mut run = start(false, true);
    effects_then_question(&mut run).await;
    let (name, reports) = outbox(&run);
    assert!(name.starts_with("refs/roundup/runs/k1/"), "{name}");
    assert!(!reports.is_empty());
}

#[tokio::test]
async fn hu11b_a_report_names_its_hold_so_an_ended_hold_can_be_refused() {
    let mut run = start(false, true);
    effects_then_question(&mut run).await;
    let (_, reports) = outbox(&run);
    assert!(reports.iter().all(|report| report["hold"] == "h1"));
}

fn conversations(run: &Run) -> Vec<(String, String, String)> {
    let origin = run.path("origin.git");
    let out = |args: &[&str]| {
        let done = Command::new("git")
            .args(args)
            .current_dir(&origin)
            .output()
            .unwrap();
        assert!(done.status.success(), "git {args:?}: {done:?}");
        String::from_utf8(done.stdout).unwrap()
    };
    out(&[
        "for-each-ref",
        "--format=%(refname)",
        "refs/roundup/conversations/",
    ])
    .lines()
    .map(|name| {
        let file = out(&["ls-tree", "--name-only", name]).trim().to_owned();
        let text = out(&["show", &format!("{name}:{file}")]);
        (name.to_owned(), file, text)
    })
    .collect()
}

#[tokio::test]
async fn hu20a_a_finished_step_pushes_the_saved_conversation() {
    let mut run = start_with(false, true, None, true, None);
    effects_then_question(&mut run).await;
    let saved = conversations(&run);
    let (lane, reports) = outbox(&run);
    assert_eq!(saved.len(), 1, "{saved:?}");
    let (name, file, text) = &saved[0];
    let agent = lane.strip_prefix("refs/roundup/runs/k1/").unwrap();
    assert_eq!(name, &format!("refs/roundup/conversations/k1/{agent}"));
    assert_eq!(file, &format!("{SESSION}.jsonl"));
    assert_eq!(text, &transcript(&run.path("out/project"), "Do the step"));
    let kinds = types(&reports);
    assert_eq!(
        kinds
            .iter()
            .filter(|kind| **kind == "conversation_saved")
            .count(),
        1,
        "{kinds:?}"
    );
    let at = kinds
        .iter()
        .position(|kind| *kind == "conversation_saved")
        .unwrap();
    assert!(at < kinds.iter().position(|kind| *kind == "question").unwrap());
    assert_eq!(reports[at]["kind"]["session"], SESSION);
}

#[tokio::test]
async fn hu20a_a_resume_ends_at_once_on_a_stop_ref() {
    let mut run = start_with(true, true, Some("k0"), true, None);
    let status = until("the run to end", || run.child.try_wait().unwrap()).await;
    assert!(status.success(), "{status:?}");
    assert!(run.seen().is_none());
    assert!(!run.path("launches").exists());
}

const RESUME_HELD: &str = "{CONV}export FAKE_CLAUDE_SESSION_HOLD={HOLD}\nunset FAKE_CLAUDE_PROMPT_LOG\nprintf 'AGENT-SCREEN-8830 '\nexec {FAKE} \"$@\"";

#[tokio::test]
async fn hu20a_the_resume_runs_agent_resume_from_the_saved_conversation() {
    let mut run = start_with(false, true, Some("k0"), true, Some(RESUME_HELD));
    let launch = until("the fake claude to start", || {
        std::fs::read_to_string(run.path("launches"))
            .ok()
            .filter(|text| text.contains("--resume"))
    })
    .await;
    assert!(launch.contains("--resume"), "{launch}");
    assert!(run.seen().is_none(), "a resume starts no new step");
    needs_you(&run).await;
    std::fs::write(run.path("session-hold"), "").unwrap();
    until("the run to end", || run.child.try_wait().unwrap()).await;
    let (_, reports) = outbox(&run);
    assert_eq!(types(&reports).last(), Some(&"question"));
}

#[tokio::test]
async fn hu25_the_answer_reaches_the_resumed_agent_as_a_message() {
    let run = start_with(false, true, Some("k0"), true, None);
    let log = run.path("prompts");
    let seen = until("the answer to reach the Agent", || {
        std::fs::read_to_string(&log)
            .ok()
            .filter(|text| text.contains("use the second approach"))
    })
    .await;
    assert!(seen.contains("\"resume\": true"), "{seen}");
}

const MARKS: &str = "case \"$1\" in plugin) exec {FAKE} \"$@\";; esac; {FAKE} \"$@\" <&0 & i=0; while [ $i -lt 50 ]; do printf 'M%03d-' $i; i=$((i+1)); sleep 0.2; done; wait";

fn marks() -> Vec<u8> {
    (0..50)
        .flat_map(|i| format!("M{i:03}-").into_bytes())
        .collect()
}

fn marks_in(bytes: &[u8]) -> Vec<u8> {
    bytes
        .windows(5)
        .filter(|w| w[0] == b'M' && w[1..4].iter().all(u8::is_ascii_digit) && w[4] == b'-')
        .flatten()
        .copied()
        .collect()
}

#[tokio::test]
async fn hu16_raw_bytes_go_to_the_outbox_in_stamped_chunks() {
    let mut run = start_with(false, true, None, false, Some(MARKS));
    let began = u64::try_from(provenance::now_ms()).unwrap();
    until("the step to run", || run.seen()).await;
    tokio::time::sleep(Duration::from_secs(11)).await;
    needs_you(&run).await;
    until("the run to end", || run.child.try_wait().unwrap()).await;
    let (_, reports) = outbox(&run);
    let chunks: Vec<(u64, Vec<u8>)> = reports
        .iter()
        .filter(|report| report["kind"]["type"] == "terminal")
        .map(|report| {
            let kind = &report["kind"];
            let bytes = STANDARD.decode(kind["bytes"].as_str().unwrap()).unwrap();
            (kind["at"].as_u64().unwrap(), bytes)
        })
        .collect();
    let joined: Vec<u8> = chunks.iter().flat_map(|(_, bytes)| bytes.clone()).collect();
    assert_eq!(marks_in(&joined), marks());
    assert!(chunks.len() >= 3, "{} chunks", chunks.len());
    for pair in chunks.windows(2) {
        let gap = pair[1].0.saturating_sub(pair[0].0);
        assert!((1..=4500).contains(&gap), "chunks {gap} ms apart");
    }
    assert!(chunks.iter().all(|(at, _)| *at >= began));
}

#[tokio::test]
async fn hu16_the_job_log_holds_none_of_the_bytes() {
    let mut run = start_with(false, true, None, false, Some(MARKS));
    until("the step to run", || run.seen()).await;
    tokio::time::sleep(Duration::from_secs(11)).await;
    needs_you(&run).await;
    until("the run to end", || run.child.try_wait().unwrap()).await;
    let (out, err) = run.child.wait_with_output_taken();
    let log = String::from_utf8_lossy(&out).into_owned() + &String::from_utf8_lossy(&err);
    assert!(!log.contains("M000-") && !log.contains("M049-"), "{log}");
}

const BURST: &str = "case \"$1\" in plugin) exec {FAKE} \"$@\";; esac; {FAKE} \"$@\" <&0 & sleep 1; head -c 3000000 /dev/zero | tr '\\0' x; printf 'END-'; sleep 3; wait";

async fn burst_reports() -> Vec<(Option<Vec<u8>>, Value)> {
    let mut run = start_with(false, true, None, false, Some(BURST));
    until("the step to run", || run.seen()).await;
    tokio::time::sleep(Duration::from_secs(8)).await;
    needs_you(&run).await;
    until("the run to end", || run.child.try_wait().unwrap()).await;
    let (_, reports) = outbox(&run);
    reports
        .iter()
        .filter(|report| {
            matches!(
                report["kind"]["type"].as_str(),
                Some("terminal" | "terminal_gap")
            )
        })
        .map(|report| {
            let kind = report["kind"].clone();
            let bytes = kind["bytes"]
                .as_str()
                .map(|text| STANDARD.decode(text).unwrap());
            (bytes, kind)
        })
        .collect()
}

#[tokio::test]
async fn hu38_an_evicted_read_puts_a_stamped_gap_record_into_the_outbox() {
    let began = u64::try_from(provenance::now_ms()).unwrap();
    let reports = burst_reports().await;
    let at = reports
        .iter()
        .position(|(bytes, _)| bytes.is_none())
        .expect("a gap record");
    let gap = &reports[at].1;
    assert!(gap["at"].as_u64().unwrap() >= began);
    assert!(gap["resumes"].as_u64().unwrap() > gap["from"].as_u64().unwrap());
    let after: Vec<u8> = reports[at + 1..]
        .iter()
        .filter_map(|(bytes, _)| bytes.clone())
        .flatten()
        .collect();
    assert!(after.ends_with(b"END-") || after.windows(4).any(|w| w == b"END-"));
}

#[tokio::test]
async fn hu38_chunks_and_gap_records_cover_every_offset_once() {
    let reports = burst_reports().await;
    let mut covered = 0u64;
    let mut gaps = 0;
    for (bytes, kind) in &reports {
        match bytes {
            Some(bytes) => covered += bytes.len() as u64,
            None => {
                gaps += 1;
                assert_eq!(kind["from"].as_u64().unwrap(), covered);
                covered = kind["resumes"].as_u64().unwrap();
            }
        }
    }
    assert!(gaps >= 1);
    assert!(covered > 3_000_000, "{covered}");
}

const HANDSHAKE: &str = "case \"$1\" in plugin) exec {FAKE} \"$@\";; esac\ncase \"$*\" in *--input-format*) cd {CMDS} && exec node {HANDSHAKE};; esac\n{CONV}printf 'AGENT-SCREEN-8830 '\nexec {FAKE} \"$@\"";

fn commands_reports(run: &Run) -> Vec<Value> {
    let shown = Command::new("git")
        .args(["for-each-ref", "--format=%(refname)", "refs/roundup/runs/"])
        .current_dir(run.path("origin.git"))
        .output()
        .unwrap();
    let refs = String::from_utf8(shown.stdout).unwrap();
    let Some(name) = refs.lines().next() else {
        return Vec::new();
    };
    let shown = Command::new("git")
        .args(["show", &format!("{name}:reports.jsonl")])
        .current_dir(run.path("origin.git"))
        .output()
        .unwrap();
    String::from_utf8_lossy(&shown.stdout)
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|report| report["kind"]["type"] == "commands")
        .collect()
}

fn names(report: &Value) -> Vec<String> {
    report["kind"]["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["name"].as_str().unwrap().to_owned())
        .collect()
}

async fn listed_run() -> Run {
    let mut run = start_with(false, true, None, true, Some(HANDSHAKE));
    until("the step to run", || run.seen()).await;
    let (client, node) = agent_node(&run).await;
    let first = until("the first list", || {
        Some(commands_reports(&run)).filter(|reports| !reports.is_empty())
    })
    .await;
    assert_eq!(first.len(), 1, "{first:?}");
    let row = json!({"name": "review", "description": "d", "argumentHint": "", "aliases": [], "builtin": false});
    client
        .request(
            "agent.signal",
            serde_json::to_value(SignalParams {
                id: node.id.clone(),
                attempt: node.attempt().unwrap(),
                payload: json!({"type": "system", "subtype": "commands_changed", "commands": [row]}),
                report: None,
            })
            .unwrap(),
        )
        .await
        .unwrap();
    until("the changed list", || {
        Some(()).filter(|()| commands_reports(&run).len() >= 2)
    })
    .await;
    needs_you(&run).await;
    until("the run to end", || run.child.try_wait().unwrap()).await;
    run
}

#[tokio::test]
async fn hu35_the_list_goes_into_the_outbox_once_per_step_and_on_change() {
    let run = listed_run().await;
    let reports = commands_reports(&run);
    assert_eq!(reports.len(), 2, "{reports:?}");
    assert!(names(&reports[0]).contains(&"deploy".to_owned()));
    assert_eq!(names(&reports[1]), ["review"]);
}

#[tokio::test]
async fn hu35_the_users_own_skills_never_go_to_ci() {
    let run = listed_run().await;
    let origin = run.path("origin.git");
    for name in ["refs/roundup/inbox/k1"]
        .into_iter()
        .map(str::to_owned)
        .chain(
            String::from_utf8(
                Command::new("git")
                    .args(["for-each-ref", "--format=%(refname)", "refs/roundup/runs/"])
                    .current_dir(&origin)
                    .output()
                    .unwrap()
                    .stdout,
            )
            .unwrap()
            .lines()
            .map(str::to_owned),
        )
    {
        let found = Command::new("git")
            .args(["grep", "-q", "mine-7731", &name])
            .current_dir(&origin)
            .status()
            .unwrap();
        assert!(!found.success(), "{name} holds the user's own skill");
    }
}
