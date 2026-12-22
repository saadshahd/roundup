use super::{
    child_run::Run,
    door_terminals::recorded_bytes,
    mode_prompt::{nested_on, row},
};
use serde_json::{Value, json};

/// Stands in for `codex`, `agy` and `opencode`, installed once the starter runs so it is not routed
/// there: takes its opening prompt from argv as each does,
/// reports as each does, and prints every byte typed into it.
const FAKE_TUI: &str = r#"#!/usr/bin/env python3
import json, os, subprocess, sys, tty
engine, argv = os.path.basename(sys.argv[0]), sys.argv[1:]
if argv[:1] == ['--version']:
    print('codex-cli 0.174.0' if engine == 'codex' else '2.5.1'); sys.exit(0)
if argv[:1] in (['models'], ['usage']): sys.exit(0)
tty.setraw(0)
def report(state): sys.stdout.write('\033]7501;state=' + state + '\007'); sys.stdout.flush()
def signal(payload):
    subprocess.run(['rup', 'signal', os.environ['ROUNDUP_AGENT_ID']], input=json.dumps(payload), text=True, stdout=subprocess.DEVNULL)
def agy_hook(event, fields):
    space = argv[argv.index('--add-dir') + 1]
    for hook in json.load(open(space + '/.agents/hooks.json'))['roundup'].get(event, []):
        payload = {'hookEventName': event, 'conversationId': '00000000-0000-4000-8000-000000000007', **fields}
        subprocess.run(hook['command'], shell=True, input=json.dumps(payload), text=True, stdout=subprocess.DEVNULL)
def opening():
    if engine == 'codex': return argv[argv.index('--') + 1] if '--' in argv else None
    if engine == 'agy': return next((a.split('=', 1)[1] for a in argv if a.startswith('--prompt-interactive=')), None)
    return argv[argv.index('--prompt') + 1] if '--prompt' in argv else None
def turn(prompt):
    report('working')
    if engine == 'codex': signal({'hook_event_name': 'UserPromptSubmit', 'turn_id': 't1', 'prompt': prompt})
    if engine == 'agy':
        agy_hook('SessionStart', {'lastUserInput': prompt})
        agy_hook('PreInvocation', {'lastUserInput': prompt, 'invocationNum': 0})
        agy_hook('Stop', {'fullyIdle': True, 'terminationReason': 'COMPLETED'})
    if engine == 'opencode':
        signal({'type': 'chat.message', 'input': {'sessionID': 'ses_1'}, 'output': {'message': {'role': 'user'}, 'parts': [{'type': 'text', 'text': prompt}]}})
    report('idle')
prompt = opening()
with open(engine + '-launches.jsonl', 'a') as out: out.write(json.dumps(prompt) + '\n')
if os.path.isfile('asks-first'): report('blocked:kind=question:id=startup/update')
elif not os.path.isfile('blank-screen'):
    report('idle')
    if prompt is not None: turn(prompt)
while True:
    data = os.read(0, 1)
    if not data: break
    print('BARRIER' if data == b'\x00' else 'BYTE:' + data.hex(), flush=True)
"#;

fn install(dir: &std::path::Path, engine: &str) {
    use std::os::unix::fs::PermissionsExt;
    let fake = dir.join(engine);
    std::fs::write(&fake, FAKE_TUI).unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
}

/// The opening prompt each launch of the fake `engine` carried, in order.
fn carried(run: &Run, engine: &str) -> Vec<Option<String>> {
    std::fs::read_to_string(run.dir.path().join(format!("{engine}-launches.jsonl")))
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

async fn codex_mode(prompt: &str) -> Run {
    let mut run = Run::start_with(|dir| {
        std::fs::write(dir.join("first-prompt-bound-ms"), "6000").unwrap();
    })
    .await;
    install(run.dir.path(), "codex");
    run.user
        .request("agent.stop", json!({"id":run.child}))
        .await
        .unwrap();
    let node = run
        .user
        .request("agent.createMode", json!({"name":"team","prompt":prompt}))
        .await
        .unwrap();
    run.child = node["id"].as_str().unwrap().to_owned();
    run
}

async fn restart_codex(run: &mut Run, request: &str) -> Result<Value, rpc::RpcError> {
    let node = run
        .user
        .request(
            "agent.restartMode",
            json!({"id":run.child,"request":request,"engine":"codex"}),
        )
        .await?;
    run.terminal = node["terminal_id"].clone();
    run.attempt = node["attempt"].clone();
    Ok(node)
}

#[tokio::test]
async fn a10127_a_codex_mode_restart_completes_without_session_start() {
    let prompt = "  /compose codex\nKeep spacing  ";
    let mut run = codex_mode(prompt).await;
    let node = restart_codex(&mut run, "codex-restart").await.unwrap();
    assert!(node["attempt"].is_string(), "{node}");
    let once = [Some(prompt.to_owned())];
    assert_eq!(carried(&run, "codex"), once);
    let retried = restart_codex(&mut run, "codex-restart").await.unwrap();
    assert_eq!(retried["attempt"], node["attempt"]);
    assert_eq!(carried(&run, "codex"), once);
    assert_eq!(recorded_bytes(&run).await, b"");
    run.finish().await;
}

#[tokio::test]
async fn a10127_a_codex_mode_that_never_shows_its_prompt_fails_and_retries() {
    let prompt = "  /compose codex\nKeep spacing  ";
    let mut run = codex_mode(prompt).await;
    let blank = run.dir.path().join("blank-screen");
    std::fs::write(&blank, "hold").unwrap();
    let error = restart_codex(&mut run, "codex-blank").await.unwrap_err();
    assert!(
        error
            .message
            .contains("Mode Agent did not start a session within 6s"),
        "{error}"
    );
    let terminals = run.user.request("terminal.list", ()).await.unwrap();
    assert!(
        terminals
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t["running"] == false)
    );
    std::fs::remove_file(&blank).unwrap();
    restart_codex(&mut run, "codex-blank").await.unwrap();
    assert_eq!(carried(&run, "codex"), vec![Some(prompt.to_owned()); 2]);
    assert_eq!(recorded_bytes(&run).await, b"");
    run.finish().await;
}

/// A7494e: a root Agent's nested Mode on `engine` starts on its saved prompt, once, under it.
async fn starts_nested_on(engine: &str) {
    let prompt = "  /compose /intent naming\nKeep spacing  ";
    let mut run = Run::start_with(|dir| {
        std::fs::write(dir.join("first-prompt-bound-ms"), "6000").unwrap();
    })
    .await;
    install(run.dir.path(), engine);
    let (starter, _agent) = nested_on(&mut run, prompt, Some(engine)).await;
    let saved = row(&run, &run.child).await;
    assert_eq!(saved["parent"], starter);
    assert_eq!(saved["mode_prompt"], prompt);
    assert_eq!(saved["engine"], engine);
    assert_eq!(carried(&run, engine), [Some(prompt.to_owned())]);
    assert_eq!(recorded_bytes(&run).await, b"");
    let notes = run
        .user
        .request("message.list", json!({"to":run.child}))
        .await
        .unwrap();
    let delivered = notes
        .as_array()
        .unwrap()
        .iter()
        .filter(|note| note["kind"] == "note" && note["body"] == prompt)
        .count();
    assert_eq!(delivered, 1, "{notes}");
    run.finish().await;
}

#[tokio::test]
async fn a7494e_a_nested_codex_mode_starts_on_its_saved_prompt() {
    starts_nested_on("codex").await;
}

#[tokio::test]
async fn a7494e_a_nested_agy_mode_starts_on_its_saved_prompt() {
    starts_nested_on("agy").await;
}

#[tokio::test]
async fn a7494e_a_nested_opencode_mode_starts_on_its_saved_prompt() {
    starts_nested_on("opencode").await;
}

#[tokio::test]
async fn a7494e_a_question_before_the_prompt_leaves_the_mode_running() {
    let prompt = "review the diff";
    let mut run = codex_mode(prompt).await;
    std::fs::write(run.dir.path().join("asks-first"), "update").unwrap();
    restart_codex(&mut run, "codex-asks").await.unwrap();
    assert_eq!(row(&run, &run.child).await["status"]["kind"], "needs-you");
    assert_eq!(carried(&run, "codex"), [Some(prompt.to_owned())]);
    run.finish().await;
}
